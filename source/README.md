<p align="center"><img src="docs/logo.svg" alt="Susuki" width="520"></p>

# Susuki

**An agent-friendly game engine for pixel-art games, running on WebGPU.** Susuki draws worlds made of sprite stacks (pixel-art objects built from
flat slices, so they turn and tilt like 3D while every pixel stays hand-placed) on the GPU, in Rust with `wgpu`.
The same code runs in a browser tab through WebGPU and as a desktop program.

- **Made to be worked on by coding agents.** Art, levels and games are code and text files, with no editor to click
  through. Every run can be checked without a window: screenshots, video, sound and pass/fail tests from the command
  line. Agents start at [AGENTS.md](AGENTS.md).
- **Pixel-exact.** Everything is drawn into a low-resolution picture and scaled up by whole pixels: objects, light,
  weather and UI share one pixel grid. No sub-pixel smear, no mixed pixel sizes.
- **Fast.** One instanced quad per slice, depth from height, no sorting: the field below draws 118,000 slices in
  2 ms on a desktop GPU. Repeated still scenery (grass, trees) can share its layers, which draws a field of 21,200
  objects more than three times faster.
- **A camera that turns and tilts**, from straight down to almost a side view.
- **Built in:** wind that bends grass and trees, time of day and night lights, rain and fog, flat sprites and
  particles, collisions, levels as JSON files, painted ground tiles, a pixel UI layer with menus, dials and bars,
  keyboard, mouse, touch and gamepad, and sound with wind and rain that follow the scene's weather.
- **Stacks that do more than stand.** An object can be see-through, tinted, tilted to any angle (it stays solid all the
  way round) and run its animation at its own speed.
- **Room for a game's own ideas.** A game can set its own camera, light shader and picture size, add its own draw
  passes, draw its HUD at the screen's resolution, and load art of its own on top of the shared pack.
- **Cutscenes in the running game.** A timed camera, actors that are moved, hidden or added for the shot without touching
  the game's state, cues, a soundtrack in step, skip, and a handoff back to the player.
- **Art as code.** Objects come from the [sprite-stack-object skill](https://github.com/andthattoo/sprite-stack-object-skill):
  slice sheets, moving parts, walk frames, blinking lamps.
- **A sculptor for objects.** A local page where a person turns an object and marks a part, an area or empty space, and
  says in a chat what should change there. The coding agent beside it writes the versions to choose from.

It is a prototype: four starter games, tested on one desktop GPU and in Chrome and Edge on Windows. See "Not done yet" below.

**[Play the demos in your browser: susuki.baylel.games](https://susuki.baylel.games)**

## In a browser

```
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli          # at the wasm-bindgen version in Cargo.lock
node tools/build-web.js                 # builds the field, Rainstrike and Aegean Rally into web/
node tools/serve-web.js                 # then open http://localhost:8080
```

`node tools/build-lab.js` builds a test page, `lab.html`: a tab for every engine feature with a small live scene and a
list of what to look for. `node tools/test-lab.js` then runs that page in a hidden Chrome or Edge and prints PASS or
FAIL: every scene starts and draws, a real pointer (or a finger, with `--phone`) lands on the right pixel, and no frame
pops while the camera turns and things fall. `--browser edge` and `--dpr 2` run it another way.

The page needs a browser with WebGPU. Assets and levels travel in one pack file inside the build.

## What is in the repository

The engine is a library (`src/lib.rs`). It knows no game. `src/main.rs` is its own viewer: a city of 10,000
objects. Starter games are built on it, to play, read and copy
(AGENTS.md says how to start a new one from them):

- `examples/field`: a windy meadow at dusk where a swordsman walks a path through a torii to a shrine and fights
  the seven bandits waiting there.
- `examples/lamplighter`: a small quiet game without fighting. Light eight stone lanterns before night falls. A coding
  agent made its first version from [the prompt on the site](https://susuki.baylel.games).
- [Rainstrike](examples/rainstrike/), a harbor brawler with six districts, paired throws and a controllable camera.
- [Aegean Rally](examples/viraj/): 26 cars and ten stages, with suspension and tire physics, rivals, damage, night
  driving and a spoken co-driver.

`tools/sculpt.js` is the sculptor, and `art/sculpts/` holds what was made with it.

Three programs are not games. `examples/stacks.rs` shows see-through, tinted and tilted objects, `examples/hooks.rs` shows
the UI shapes, the sharp HUD and a game's own camera and drawing, and `examples/lab` is the browser test page's program
with a scene for each feature.

![the lamplighter by a burning lantern in the dark meadow](docs/lamplighter.png)

![a rally car over a crest on the Bozburun coast](docs/viraj.png)

![wading through thick grass](docs/field-1.png)
![a hit in the shrine yard](docs/field-3.png)

(Also docs/field-2.png, a hit on the path, and docs/field-4.png, at the shrine. All four are 640 x 360 pictures
drawn off-screen with a stand-in player at the keys, saved at twice their size: frames 215, 342, 1147 and 2150 of
`cargo run --release --example field -- --bench`.)

## Run it

Aegean Rally's art and music make up most of the repository: a plain `git clone` downloads about 290 MB. Without that
game it is about 20 MB:

```
git clone --filter=blob:none --no-checkout https://github.com/Baylel-Games/susuki
cd susuki
git sparse-checkout set --no-cone '*' '!examples/viraj/**'
git checkout main
```

`git sparse-checkout disable` fetches the rally too, later.

```
cargo run --release --example field     # the playable field
cargo run --release --example lamplighter
cargo run --release --example rainstrike
cargo run --release --example viraj     # Aegean Rally
cargo run --release                     # the engine's viewer: a window with the city
```

The `assets` folder is in the repository. To rebuild it (the skill's example page is not in this repository; it
comes with the sprite-stack-object skill):

```
node tools/export.js path/to/sprite-stack-viewer.html art/field-objects.html art/characters.html   # objects: the city's five, the field's ten, the characters
node tools/make-sprites.js   # flat sprites: assets/sprites
```

`tools/export.js` with no pages exports only the skill's example page (the city's objects), which is not enough for
the field. A page may have any file name; a last argument that is not an existing file is the folder to write to. `node tools/make-sprites.js out/x --contact` also writes enlarged contact sheets to look at.

Field keys: WASD or arrows run (as seen on screen), the left mouse button (or J) strikes, the right one (or F) guards,
Q whirls, E looses a gale, R, Space or Shift dashes, Esc pauses, M turns the sound off and on. The camera follows the player and
stays as it is (`--tilt DEG` starts it at another angle; a game chooses this with `Play::fixed_camera`). 1-4 pixel size, 0 zoom out, L lighting, O outline. The title bar shows the player's health and how many bandits are left.

City window keys: WASD or arrows move, Q/E turn, T/G tilt, 1-4 pixel size, 0 zoom out, Space auto camera, L lighting, O outline, Esc quit.
The title bar shows objects in view, slices drawn and frame times.

```
cargo run --release -- --bench                  # no window: timings for a 960 x 540 picture
cargo run --release -- --bench --fit            # the whole city in one picture, every object in view
cargo run --release -- --compare                # draw each object like the skill's viewer and count differing pixels
cargo run --release -- --help                   # every flag, and the test scenes (sway-test, sprite-test)

cargo run --release --example field -- --bench                      # a stand-in player walks the field and fights; timings at the end
cargo run --release --example field -- --bench --scene fight-test   # a scripted fight in a small arena, with PASS/FAIL checks
```

`cargo run --release --example field -- --bench --size 640x360 --frames N --shot f.png --shot-scale 2` saves frame N of that walk; the frame
numbers of its hits and stops are printed at the end of a run. `--frames N` works the same way in the fight test: it
stops the script early and reports only the checks it got to (`--shot-frame N` saves frame N and runs on to the end).

## In-game cutscenes

A game can play a cutscene over the scene it is running, written in Rust like the rest of the game:

- **A clock.** A `Sequence` of so many seconds that can pause, seek, be skipped (Space) or be cancelled, with named
  cues that reach the game in order as they are passed.
- **A camera for the shot.** `Track`s of keys with easing move, turn, tilt and shake the camera. It starts from the game's
  own camera and is applied for the frame only, so the game's camera is where it was when the shot ends.
- **Actors.** A `Shot` can hide an object, draw an edited copy of it somewhere else, hold one of its frames, or add
  objects that exist only for the shot. Nothing in the scene is moved: collisions and the game's state stay as they are.
  An actor can be tinted, see-through or tilted like any object.
- **The rest of the frame.** The sequence says whether the game goes on updating, whether the controls reach it, whether
  wind and particles keep moving and whether the HUD is drawn.
- **A soundtrack** that follows the clock, through pauses and seeks.
- **A handoff.** `Play::finish_sequence` is told whether it ended, was skipped or was cancelled, and makes what was shown true.

It is four optional methods of `Play` (`sequence`, `direct`, `cue`, `finish_sequence`); a game without them is unchanged.
[The cutscene guide](docs/cinematics.md) has the details.

```
cargo run --release --example lab -- --bench --scene cutscene    # plays one off-screen: PASS/FAIL
cargo run --release --example lab -- --scene cutscene            # in a window: Space skips it, and it plays again
```

The same scene is the Cutscene tab of the test page. Its code is `Cutscene` in `examples/lab/main.rs`.

## The sculptor

`node tools/sculpt.js` serves a page at http://127.0.0.1:8090 that shows one sprite-stack object. A person turns and
tilts it and marks what should change: a named part, a painted area, or a box of empty space to build in. They say what
they want in a chat with a coding agent, with the page open beside it. The agent reads what is open and selected
(`--state`), writes code that draws voxels, looks at the result from four sides (`--preview`) and puts up to four versions
in the page (`--push`). The person keeps one, or none.

- An object is its list of changes, replayed in order: any change can be taken out again and put back.
- Only what is selected can change, whatever the code does.
- Objects already in `art/` can be opened and changed, and a finished one is exported as an art page for
  `tools/export.js`, like any other object.
- There are no painting tools and no API keys: the work is done by the agent in the chat. It needs only Node.

[AGENTS.md](AGENTS.md) has the loop an agent follows, and `tools/sculptor/AGENT.md` what its code may call.
`node tools/test-sculpt.js` checks the object model and the export without a browser.

## Saves

Games can save their own Serde snapshots to a versioned JSON progress slot, with a backup that
is used when the save is damaged. The same calls write files on the desktop and local storage in
a browser. See [the save guide](docs/saves.md) and run `cargo run --example save` for a console
example. Games decide when to save and how to restore; the field keeps only its options.

## Levels, weather, gamepad, browser

- **Levels are files.** `src/level.rs` saves and loads a scene as JSON: every still object (id, place, turn,
  paint), the ground, wind, time of day, lights, weather, named marks (where the player and the bandits start, a
  route) and walls. The field plays `levels/field.json`; `--level FILE` plays another, `--save-level FILE`
  plants the field by rule (`examples/field/field.rs`) and writes it. Edit the file, run again. There is no
  in-window editor.
- **Time of day.** `Scene::day` (0 midnight, 0.5 noon) colours the picture, and `Scene::lights` give back the
  painted colours round them by night, on the ground and on whoever walks in. The field starts at sunset and a
  day takes six minutes; `--day T` holds a time, N in a window runs it forward.
- **Water and weather.** A meadow can have a stream (the field's path fords one; it does not slow anybody).
  `--rain X` and `--fog X` (0 to 1), or B in a window, go through clear, rain, fog and both.
  `--dither fine` or `coarse`, or P in a window, fades light, lamp glow and fog on the ground in a checkered
  pattern instead of random specks, and `--light-steps N` sets how many steps a light has (`Scene::dither`).
- **Fighters are sprite stacks.** `art/characters.html` draws the swordsman and the bandit as stacks, one object
  per animation; the game uses them when the assets have them and the flat sprites otherwise.
- **Sound.** `src/sound.rs` (over [rodio](https://github.com/RustAudio/rodio)) plays short clips left and right, loops
  a piece of music, and makes wind and rain as it goes: the wind swells with the same gusts that bend the grass
  where the player stands. A game says `has_sound` and plays its sounds in `Play::sound`. The field makes its fight
  sounds from noise and tones (`examples/field/sounds.rs`), so the only sound file is its music,
  `music/field.ogg` (Vorbis; `.mp3`, `.flac` or `.wav` work too, Opus does not). In the browser build it is part of the
  download. Nothing sounds
  before the first key or click, M or `--mute` turns it off, and `--bench --wav FILE` writes a run's sound to a file.
- **Video.** `--bench --video FILE` films a run at 60 frames a second without loss (needs ffmpeg), and a game can direct its
  own camera through `Play::camera`. `node tools/make-reel.js` films the field's trailer and cuts it to the music.
- **Gamepad.** Left stick or d-pad moves, right stick turns and tilts the camera (not in the field), A/X or the right trigger
  strikes, B or a bumper dashes, Y whirls, a press of the right stick looses a gale, the left trigger
  guards, Start starts again. Written without a pad to hand: untested.
- **Browser (WebGPU).** `node tools/build-web.js` then `node tools/serve-web.js` and open
  http://localhost:8080. Setup once: `rustup target add wasm32-unknown-unknown` and `cargo install
  wasm-bindgen-cli` at the wasm-bindgen version in Cargo.lock. Assets and levels travel in one pack
  (`src/files.rs`). `?day=0&rain=1` after the address sets flags. Tested in Chrome and Edge; see "In a browser" above
  for the test page.
- **UI layer.** `src/ui.rs` draws rectangles, bars and text (a built-in 5 x 7 font) in the picture's own pixels, in
  one pass over the finished picture. It has icons, key caps, fades, `Ui::over` to put something over a thing in the
  world, and a `Menu` of buttons, sliders and switches that keys, mouse and gamepad work. A game fills it each
  frame in `Play::ui` and can ask to restart or quit. The field uses it for health, spirit, a bar with the
  abilities, their keys and whether they are ready, tips that teach each ability when it first helps, and title,
  pause (Esc), options, controls, won and lost screens (`examples/field/hud.rs`);
  `--ui title|pause|options|controls|won|lost` shows one for a picture. The options (volumes, screen shake, tips) are
  kept with the engine's saves (`examples/field/settings.rs`).
- **See-through, tinted and tilted objects.** `Object::opacity` and `Object::tint`, and the alpha of `Sprite::tint` for a
  character. A see-through object is one even surface, however many of its slices overlap, and is still lit, outlined
  and hidden by what stands in front. `Object::pitch` and `Object::roll` tilt an object about a point on its axis: it is
  drawn as solid slabs, so it has no holes at any angle, and its shadow follows. `scene::tilt_lift` rests a tilted object
  on the ground. `Object::speed` runs one object's animation faster, slower, frozen or backwards.
  `cargo run --release --example stacks -- --help` lists scenes of all of these.
- **Ground tiles.** `Scene::tiles` paints the ground from a sheet of square tiles, each turned or mirrored as the map
  says; empty cells show the built-in ground. A level file holds the map (`levels/tiles.json`,
  `--scene tiles` in the field). Tiles take light, night, fog and rain like the ground, and shadows darken them without
  hiding what is painted. `Scene::shadow_edge` (`--shadow-edge N`) dithers a shadow's rim.
- **Round and slanted UI shapes, and a sharp HUD.** `Ui::disc`, `ring`, `arc`, `pie`, `line`, `slant` and `slant_bar`
  make dials, minimaps and angled bars. `Play::hud_scale` draws the whole UI at the window's resolution, over the
  stretched picture, so text stays crisp over a coarse scene.
- **A game's own camera, light and drawing.** `Play::camera` and `Play::tilt` set the camera every frame,
  `Setup::lighting` gives a light shader and `Setup::size` a fixed picture size, `Play::frame` changes what is drawn,
  and `Play::pass` draws with the game's own pipelines before the light or into the finished picture.
  `examples/hooks.rs` does all of it.
- **Packs.** A game loads the shared `assets/` and then a folder of its own (`app::main_with`), exported with
  `node tools/export.js --out DIR --over assets`. Lamplighter does. Slices and sprites are packed into the atlas with a
  skyline packer: the shared atlas is 4096 x 1674 where it was 4096 x 2521.
- **Touch.** A finger is the pointer with the left button held, so menus can be tapped. There are no on-screen
  controls for moving: that is a game's business.
- **Object grid.** Still objects are kept in 96 px squares, so a frame looks only at the squares in view. The
  picture is identical; on the field it makes no measurable difference, since nearly all the time there goes to
  writing 120,000 slices. Larger worlds have not been timed.

![the pause screen](docs/ui-pause.png)
![the options](docs/ui-options.png)
![the abilities and a tip](docs/ui-abilities.png)
![see-through and tinted objects among solid ones](docs/see-through.png)
![tilted objects, some see-through, tinted or scaled](docs/tilt.png)
![a tiled path at night, under lantern light and shadows](docs/tiles.png)
![a HUD of dials and slanted bars at the screen's resolution over a coarse scene](docs/hud.png)
![night at the shrine](docs/field-night.png)
![rain and fog at dawn](docs/field-rain.png)

## The field

- **Skills** (`examples/field/game.rs`). A *guard* raised just before a cut lands turns it aside and leaves the bandit
  stunned for about a second; it is free. A *whirl* cuts everyone round the player twice. A *gale* is a wave of wind
  that runs along the ground, flattens the grass and hits everyone in its way once. Whirl and gale cost one spirit
  each (three boxes under the health bar); cuts that land give a quarter back, a turned blow a whole one, and it
  fills slowly by itself.
- **Scenery** (`art/field-objects.html`, drawn with the skill): grass, pampas, maple, pine, rock, stone lantern,
  torii, shrine, fence, banner, three paints each. `examples/field/field.rs` places about 34,500 of them by rule from a seed:
  grass in drifts with clearings, pampas in clumps, trees by kind, a fenced yard.
- **The edge**: a belt of trees stands inside the world's edge, with walls (not drawn) along its inner side, 96 px
  in, and a fence where the path leaves southward. The camera stops where its picture would show past the world's
  edge; beyond it the ground shader paints only dark.
- **Ground**: painted by the light shader from the world position (grass floor, bare earth, a path, the yard). The
  same noise is computed in Rust, so tufts are planted where grass is painted.
- **Wind**: swaying objects are bent by moving their slices sideways by whole pixels, more the higher the slice, with
  gusts that roll across the field. Fighters push grass aside, and grass and pampas they stand in are trodden down:
  the slice shader leaves out the upper slices near a fighter (all but the lowest 3 px within 15 px, more further
  out) and darkens the rest, so a fighter in thick grass stands in a dark hollow and is seen whole.
- **Sizes**: the buildings and trees were drawn small next to the 30 px characters. Stretching them when they are
  drawn (`Object::scale`, which still exists) makes their pixels bigger than everything else's, so instead the
  exporter redraws them at the sizes the field wants (`sizes: [1.5, 2]` in the page gives `id@1.5` and `id@2`,
  enlarged slice by slice with the Scale2x rule) and the field asks for the nearest (`Assets::sized`). Every pixel
  on screen is one size.
- **Characters and effects** (`tools/make-sprites.js`): flat sprites in 8 directions, drawn into the same picture and
  depth buffer as the slices, so they go behind and in front of things without sorting. Slash arcs, sparks, blood,
  dust and falling petals are CPU particles.
- **The fight** (`examples/field/game.rs` on the engine's `src/collide.rs`): a fixed 120 Hz step; circles and boxes that cannot be walked
  through; a slash that hits what is in its arc; knockback, hit flash, hit-stop and screen shake. Bandits come at the
  player's side as the picture shows it, not from above or below, where one fighter hides the other. The dead fall
  to one side and go dark.

## How it draws

- **One quad per slice.** By default each ordinary slice in view is one instance in a single draw call. Slices are trimmed
  to the rectangle their pixels cover and packed into one atlas.
- **Repeated scenery can share its layers.** Normally the CPU writes one record for every slice of every object in view,
  every frame. With `scene.share_scenery = true`, still objects without frames, moving parts or a bob (grass, trees) send
  their layers once for each model and paint, and one small record for each object; the vertex shader does the rest.
  The picture is the same, pixel for pixel. Store such objects first in `Scene::objects`: sharing ends at the first
  object in view that cannot be shared, so that slices at equal depth stay in the order they were stored, and
  `--bench` prints where it ended. Tinted, see-through and tilted objects keep their own path. Shared slices are not in the
  instance list `Play::frame` can edit. A game with its own `main` gets it through `Scene::emit_with` and
  `Renderer::set_extras`. Compare `cargo run --release --example lab -- --bench --scene grove` with `--scene grove-plain`,
  or switch between them in the test page's Shared scenery tab.
- **No sorting.** A slice's depth is how far it is raised. At any one screen pixel, the slice raised further is the one
  nearer the camera, so the depth buffer gets overlaps right between slices, parts and objects alike.
- **The same pixels as the skill.** The fragment shader finds the slice pixel under a screen pixel exactly as the
  skill's JavaScript does (un-squash, un-rotate, floor), and the picture is drawn at one screen pixel per slice pixel,
  then stretched over the window.
- **Lighting is one full-screen pass.** The slice pass also writes each pixel's height. The light pass reads the heights
  around a pixel for walls, shade and lit edges, draws the outline, and adds the lamp halos. A 1/8-size mask of where
  lamps are keeps the halo loop off pixels no lamp can reach.
- **Tinted, see-through and tilted objects take a second path.** Their slices are drawn as slabs one slice thick, and
  the shader finds the nearest painted surface in each (`shaders/slabs.wgsl`). See-through ones go to a picture of
  their own, which the light pass lays over the solid scene at each object's opacity (`shaders/see_through.wgsl`). A
  frame without such objects runs neither.
- **Ground tiles are read in the light pass.** The map is a texture of tile numbers and the sheet a second one; the
  pass looks up the tile under each ground pixel before it lights it.
- **Animation is data.** `tools/export.js` samples the skill's motion functions (`turn`, `move`, `lift`, `bob`) 120 times
  a second over the object's loop. Walk frames pick a sheet by time; blinking lamps are switched in the shader.

## What was measured

On an RTX 5080 (Vulkan), release build, off-screen, 10,104 objects in the city. "Frame" is building the slice list on
one CPU core, uploading it, and waiting for the GPU to finish.

| Picture | Objects in view | Slices drawn | Frame | GPU part |
| --- | --- | --- | --- | --- |
| 960 x 540 | 374 | 14,000 | 0.5 ms | 0.2 ms |
| 1920 x 1080 | 1,330 | 50,000 | 1.3 ms | 0.65 ms |
| 5504 x 3620 (whole city) | 10,104 | 375,000 | 9.2 ms | 5.5 ms |

A city of 100,000 objects with a 1920 x 1080 picture takes 1.6 ms a frame: objects out of view cost only the check that
skips them.

`--compare` against the skill's own renderer, 15 pictures: no pixel differs by more than 2 levels out of 255; 250 of
904,000 pixels differ at all (rounding in the halo).

The field, 34,527 objects, with the stand-in player walking and fighting:

| Picture | Objects in view | Slices drawn | Frame | GPU part |
| --- | --- | --- | --- | --- |
| 960 x 540 | 6,400 | 118,000 | 2.0 ms | 0.14 ms |
| 1920 x 1080 | 25,500 | 478,000 | 6.7 ms | 0.45 ms |

The field's camera looks down from 30 degrees, which shows twice as much ground as the city's view and draws a
layer for every px of height (at the city's tilt the same walk takes 1.0 ms). Most of the field's frame is the CPU walking all 34,500 objects to find the ones in view and writing their slices;
there is no grid to skip the far ones yet. The game step itself takes 0.003 ms.

The `--compare` figures above were for the city's five objects. With the field's ten and their 16 redrawn sizes there are 93 pictures, and
still no pixel differs by more than 2 levels (swaying objects are compared standing still, since the skill's viewer
has no wind).

Shared scenery, on the same machine: a field of 21,200 objects (`--scene grove` of the lab), 17,500 of them in view at
1600 x 900, 341,000 slices.

| | Building the list | Upload | Frame |
| --- | --- | --- | --- |
| Ordinary | 3.4 ms | 1.0 ms, 16 MB | 5.0 ms |
| Shared | 0.7 ms | 0.1 ms, 0.8 MB | 1.5 ms |

The GPU's part is the same 0.5 ms either way: what is saved is the CPU writing and sending the list.

The newer features, on the same machine: with none of them in use a frame costs what it did. See-through objects add
about 0.03 ms to the light pass at 1920 x 1080 and one draw pass; twelve tilted gunships at 1500 x 760 take 0.14 ms in
the slices pass; tiles take a few microseconds. `docs/release-notes-engine-features.md` has the details of every
feature, its limits and what changes for existing code.

## Not done yet

- The newer engine features run in Chrome and Edge 159 on Windows, checked by `node tools/test-lab.js`: every scene of the
  test page starts and draws without an error, the pointer lands on the exact pixel at 1, 1.5, 2 and 3 device px to the
  CSS px, and no frame pops while the camera turns or things fall. Touch was tried on a phone-sized page in Chrome, not on
  a phone. Not tried: Safari, Firefox, a real phone, and a native window. Whether motion looks right is still for a person.
- See-through things do not blend with each other: the nearer one shows. A see-through lamp casts no halo, effect
  particles are not hidden by see-through things, and a see-through object has no outline where it crosses a solid one.
- A tilted object is lit with one height for each slice, does not sway, and looks slightly different from the same object
  upright at the moment it starts to tilt. Its shadow sits a little further off than an upright object's.
- Shared scenery ends at the first object in view that moves, has frames or parts, is scaled or raised: one such object
  stored first switches it off for everything after it. Nothing groups objects by itself yet. It was measured on one
  desktop GPU.
- Cutscenes were checked off-screen and on the test page in Chrome, not by a person in a window: skipping, pausing, keys
  held through a locked cutscene, a gamepad and the soundtrack's timing by ear are untried. A soundtrack must be
  uncompressed 44.1 kHz stereo PCM built into the program (about 10 MB a minute), not the Ogg, MP3 or FLAC that music
  can be. A held frame needs an object with a frame rate, and a tilted actor always has its shadow.
- The sculptor opens no object with frames, moving parts or a bob, paints solid colours only, and its previews use the
  engine's camera angle, not the tilt the person has in the page.
- `see_through.wgsl` repeats the relief shading and the time-of-day block of `light.wgsl`: change both together.
- There is one tile layer, tiles do not animate, and no key in a window changes `shadow_edge`.
- `--video`, and `--shot` in a window, leave out a screen-resolution HUD.
- Rainstrike and the rally still have their own `main`. The `Play` hooks cover their light shader, picture size, camera,
  extra sprites and HUD, but not their input handling, sound, menus or bench flags, so neither has been moved over.

- The field was built without anyone playing it: everything about its feel (run speed, slash timing, hit-stop,
  shake, knockback, wind, how dangerous the bandits are) was set from still pictures and numbers, and has been
  played only briefly since. None of it is tuned by hand yet.
- The skills have numbers set the same way. They are drawn with the swing's pictures, having none of their own, and
  bandits do not know about them: nobody dodges a gale. The sounds were balanced by measuring recordings, not by ear.
- The bandits fight back but are simple: two close with the player while the rest pace round the fight, their cuts
  come one after another, and a bandit that has been staggered takes the next hits standing and swings through
  them. A stand-in player that never dodges dies in the yard; one that dashes away from every raised sword is
  never hit, so the balance for a person at the keys is a guess. They walk straight to their place with no
  path-finding, there is one kind of bandit. There is no key rebinding, and the font has
  only the letters from space to ~.
- Whatever stands in front of a fighter (a tree, the torii, the shrine, a lantern) is drawn with most of its pixels
  left out over the fighter's body, so they show through a dotted window; how that looks in motion has not been
  seen. A character directly behind another character is still hidden. The trodden hollow follows a fighter at
  once and springs back at once behind them: there is no trail.
- Characters are lit as one flat height. Scenery comes in two or three sizes of each kind, not any size.
- The slash arc is one picture turned to the facing; it keeps playing during hit-stop. Particles do not collide with
  objects. Dead bodies lie where they fall and can overlap a lantern; they leave no blood on the ground. The light
  that arcs and sparks throw on the ground is faint against the field's bright ground. Fallen maple petals are the
  red of blood.
- The walls at the edge of the field are not drawn: what stops the player is the line where the belt of trees begins.
  Seen whole (a picture far larger than the game's) the planting still ends on a straight line at the world's edge.
- Bent grass only shifts sideways and sinks; a shadow follows a quarter of its object's bend, not all of it.
- Only tested on one machine (Windows, Vulkan), and the browser build in one browser, for a few seconds.
- The stacked fighters have not been watched in motion. Their sword is shorter than the flat sprites', the dash
  pose reads weakly from the front, the slash has a streak baked in under the game's own arc, and the dead no
  longer go dark.
- Rain and fog are drawn over the picture only: nothing gets wet, grass does not react, lights do not cut the fog.
  The stream is paint on the ground: no splashes, no slowing, no bridge.
- Lights are limited to the 16 nearest the camera and cast no shadows.
- The slice list is rebuilt for every object in view every frame. Objects that did not move could keep theirs.
- Drawing the top slice first was meant to let the GPU skip hidden pixels; it made no measurable difference.
- Shadows fall on the ground only, not on roofs. Objects that overlap in the world cut into each other.
- The streets and the meadow are drawn by the ground shader; there is no tile map.

## License

MIT, see [LICENSE](LICENSE). That includes the music. The exception is the recorded engine sounds in Aegean Rally
(`examples/viraj/art/engines.wav`): they are made from recordings under CC BY 3.0 and CC0, whose authors are named in
[engine-credits.txt](examples/viraj/art/engine-credits.txt). Keep that file with them.
