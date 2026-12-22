# Sector Zero (Bio-Purge)

A small twin-stick shooter built on Susuki: a lone marine in the dark of **Lab 07 (Containment)**, a flashlight, four
guns and three waves of aliens coming out of the floor vents. It is the first playable version of 《深空清道夫》 /
Sector Zero, started from the engine's `examples/field` fighting starter as `AGENTS.md` suggests.

## Run it

From the repository root:

```sh
# play in a window
cargo run --release --example sectorzero

# off-screen: a stand-in marine plays all three waves and prints PASS/FAIL
cargo run --release --example sectorzero -- --bench

# a frame as a PNG, every pixel 2 x 2
cargo run --release --example sectorzero -- --bench --frames 1101 --shot-frame 1100 \
    --shot out/sectorzero.png --shot-scale 2

# what it would sound like, as a WAV
cargo run --release --example sectorzero -- --bench --wav out/sectorzero.wav

# unit tests (no GPU needed), including a headless full auto-play run
cargo test --release --example sectorzero

# pictures of the menus: --ui title | playing | pause | options | controls | won | lost
cargo run --release --example sectorzero -- --bench --frames 40 --ui title --shot out/title.png --shot-scale 2
```

`--bench` never opens a window. Without it the game opens one and waits for keys; Esc pauses (if `has_menu`).

## Controls

| Action | Key |
| --- | --- |
| Move | `W A S D` / arrows / left stick |
| Aim (and the flashlight) | mouse pointer / touch pointer |
| Fire (hold for automatic fire) | left mouse button, `J` |
| Dash (brief invulnerability, cooldown ring) | `Space` / `Shift` |
| Previous / next gun | `Q` / `E` |
| Flashlight on / off | `F` / right mouse button |
| Pause | `Esc` |
| Volume, sound, pixel size, lighting | engine keys: `N`, `B`, `P`, `M`, `L`, `O`, `0`–`4` |

The number keys `1`–`4` change the engine's pixel size, so weapon switching is on `Q`/`E` instead. The flashlight is on
by default and follows the aim. On a touch screen the finger is the aim and fire button (single pointer); a full
twin-stick virtual pad on top of the engine's single-pointer touch input is still to do (see "Not in this version").

## What is in this version

- **Lab 07**: a 1120 x 720 px room painted with a 16 px tile layer: steel floor plates, hazard bands, vent grates,
  a cable and a drain, wall ring. Six crates and four fuel barrels are destructible; barrels explode.
- **Darkness, flashlight and lamps**: the lab has its own night grade; a four-light flashlight beam follows the aim,
  four pulsing red emergency lamps sit on the walls, two cool ceiling lamps, nests glow green, and muzzle flashes and
  explosions throw short-lived orange light. Sprites are lit too (see "A note on lighting" below).
- **Marine**: 100 HP + up to 60 armour (armour soaks 65% of a hit first), 112 px/s, a 0.16 s dash at 560 px/s with
  invulnerability frames and a 0.68 s cooldown, hit i-frames, knockback, white hit flash and a red hurt flash.
- **Four guns** (ammo and stats in `WEAPONS` in `game.rs`):
  - **Dual pistols** — infinite ammo, alternate sides, fast.
  - **Pump shotgun** — 7 pellets in a cone, heavy knockback, short range.
  - **Assault rifle** — high rate of fire, accurate, middle range.
  - **Rocket launcher** — arcing-less fast rocket, direct hit + 84 px blast, big screen shake, blows up crates and
    barrels, scorches the floor.
  Ammo is refilled when a wave is cleared; kills drop ammo pickups too.
- **Five enemies** (`Foe` in `game.rs`):
  - **Runner** — fast melee swarmer.
  - **Spitter** — keeps its distance and lobs glowing acid globs that leave acid stains.
  - **Brute** — slow, armoured, 230 HP, heavy knockback resistance, shows a big health bar.
  - **Kamikaze** — accelerates, lights a 0.32 s fuse when it gets close, then explodes; can also be killed at range
    (and its death explosion hurts its neighbours).
  - **Nest / spawner** — stationary, 155 HP, hatches runners every 2.6 s, glows green, stops when destroyed.
- **Three hand-tuned waves** with vent spawn points, a nest in waves 2 and 3, brutes in wave 3, a short resupply
  intermission and a win screen.
- **Loot**: coins, medkits (+25 HP, more likely when hurt), ammo boxes and armour (+20) with a little magnetic pull
  and a bob animation. Crates drop coins/ammo/medkits.
- **Battlefield traces**: alien deaths stamp green blood tiles into the ground's tile map (2x2 of 16 px cells per
  kill, bigger for brutes/nests); acids leave green puddles; explosions and broken props leave scorch marks; player
  hits leave red blood; empty shell casings stay on the floor (up to 90). Decals are not entities: they are cells of
  the same `TileMap` the floor uses, so they cost nothing per frame and take the lighting.
- **HUD and menus**: HP/armour bars with damage drain, coins/kills/wave/hostiles, four-slot weapon bar with ammo and
  active highlight, dash meter, flashlight state, enemy health bars (big foes always, small ones while hurt), wave
  banners, crosshair that opens with recoil and turns red over an alien, hurt/low-health vignette, title, pause,
  options (master/fight volume, screen shake), controls, won and lost screens. Settings are saved as
  `susuki-sectorzero`.
- **Sound**: every effect is synthesised in code at start-up (pistols, shotgun, rifle, rocket, explosion, hit, kill,
  hurt, death, pickup, dash, switch, empty click, wave horn, victory chord, acid, break). `music/sectorzero.ogg`
  (or `.mp3`, `.flac`, `.wav`) is played if present. Sound can be recorded with `--wav`.
- **Stand-in marine (`Auto`)**: plays the whole game with no keys: picks targets (kamikaze and close spitters
  first), leads shots, switches to shotgun up close / rifle at range / rockets against brutes, nests and clusters,
  kites the crowd while circle-strafing, grabs loot between waves, dashes out of bites and acid, and avoids the
  walls. `--bench` prints PASS/FAIL lines and exits 1 on failure.
- **Tests** (`cargo test --release --example sectorzero`): walls hold, armour then HP absorb, dash i-frames,
  pistols fire and kill and drop loot, shotgun fires 7 pellets, the HUD menus work, the weapon bar fits 640x360, and
  the stand-in marine clears all three waves headlessly.

## Files

| File | What |
| --- | --- |
| `main.rs` | `Play` implementation: input, mouse-to-world aim, bench/auto wiring, scenes |
| `game.rs` | The fight: marine, guns, enemies, waves, loot, decals, lights, `Auto`, unit tests |
| `lab.rs` | Lab 07: tile map, wall colliders, prop/lamp/vent positions, sky grade |
| `hud.rs` | HUD, crosshair, menus, options, controls, end screens, HUD tests |
| `sounds.rs` | Synthesised sound bank and event playback |
| `settings.rs` | Saved volume and shake settings (`susuki-sectorzero`) |
| `tools/make-art.js` | Draws all sprite sheets and the lab tile sheet in code (Node, no packages) |
| `assets/` | Generated sprites, tile sheet and empty object pack |

Rebuild the art after changing `tools/make-art.js`:

```sh
node examples/sectorzero/tools/make-art.js
```

The game starts with `app::main_with(&["assets", "examples/sectorzero/assets"], ...)`, so the shared Susuki assets
(flat effect sheets `spark`, `hit`, `blood`, `dust`) are loaded first and Sector Zero's own sheets (`sz-*`) after them.

## Browser build
+
+```sh
+node examples/sectorzero/build-web.js            # writes out/sectorzero-web/ (index.html, sectorzero.js, sectorzero_bg.wasm, ~8 MB)
+```
+
+One-time setup: `rustup target add wasm32-unknown-unknown` and `cargo install wasm-bindgen-cli --version 0.2.130`.
+The script packs the shared assets, this game's assets, levels and music into `target/sectorzero.pack` (embedded in
+the wasm), builds the wasm32 example, runs `wasm-bindgen --target web` and copies `web.html` as `index.html`. The page
+checks `navigator.gpu` and shows a loading bar with the keyboard hints. It was smoke-tested in headless Chrome 159
+with WebGPU: the title screen draws, clicking Start enters the fight, moving and holding fire changes the picture and
+there are no console errors or warnings.
+
+## A note on lighting

Susuki's light pass samples a flat sprite's light at the ground point *one whole sprite height below the pixel*
(in screen y, divided by the squash). At this camera tilt that is roughly 20–60 world px in +y for our sprites, while
the floor is sampled at its own ground point. Sector Zero therefore emits gameplay lights in pairs: one at the logical
place (floor, beam) and one shifted +32 px in y for the sprites standing in it (flashlight, marine, nests). Without
that, sprites in a horizontal beam look almost black even when the floor under them is bright. Keep this in mind if
you change light radii or the tilt.

## Not in this version (next steps)

- Shop/armory between sectors, permanent upgrades, implants and an endless survival mode (the design doc's meta
  loop); coins are collected and shown, but there is nothing to spend them on yet.
- The plasma/flamethrower gun, more room types (reactor, armoury) and a modular room/corridor map.
- Touch twin-stick virtual joysticks, aim assist and a mobile layout. The engine's `Play` API exposes one pointer and
  a move vector; true two-finger sticks need a custom `main` (as Rainstrike has) or a browser-side touch layer.
- Sprite pooling / spatial grid. Counts here are small (<= 30 aliens, short-lived shots), so the fight is already
  ~0.001 ms of CPU game step and ~1.8 ms per frame including the GPU on an Apple M4; larger hordes would want a
  grid and pools.
- Music, ambient drone, more art variation (paint variants, elite colours), gamepad right-stick aiming (the pad's
  right stick currently turns nothing because the camera is fixed; map it to aim in a custom input layer).
- Balance: the stand-in marine currently clears the sector without losing HP; real players will find it fairly
  gentle. Enemy counts/damage/speeds are constants at the top of `game.rs` and in each `Foe::spec` arm.
