# Rainstrike

![A fight at the station](../../docs/rainstrike.png)

Explore a harbor in the rain. Walk across the bridges or use the number keys to visit six districts. Each has a different camera angle and eight rivals who wait for your first move. The four nearest engage while the rest circle.

## Run from a fresh clone

Run these commands from the repository root. The sprite sheets, **Digital Empire** and the combat sounds are included.

```sh
cargo run --locked --release --example rainstrike
cargo test --locked --release --example rainstrike
```

With a GPU, render the districts, pause menu and a scripted fight without opening a window. The images go to `out/rainstrike-preview/`.

```sh
cargo run --locked --release --example rainstrike -- --bench
```

## Controls

| Key | Action |
| --- | --- |
| WASD or arrows, Shift | Walk relative to the camera, hold Shift to sprint |
| J / K | Chain punches / sweep kick |
| L | Hold to guard, tap just before impact to parry |
| U | Grab a nearby rival and steer the throw with WASD |
| I | Throw a returning disc |
| Space | Dodge in the direction of travel or backstep when stationary |
| Q / R, T / G, C | Orbit, tilt, restore the district view |
| Right drag, wheel | Move the camera, adjust tilt |
| E | Use a turquoise console |
| 1–6 | Station, Night Market, Ferry, Arcade, Garden, Air Taxi |
| Enter | Restart the current encounter |
| Esc | Pause or resume |
| M / F | Toggle music / browser fullscreen |

In the pause menu, use the arrows and Enter or click a row. **C** shows controls, **D** opens district travel and **R** restarts the fight. Drag the audio sliders, or press **Tab** and use Up/Down to select a channel and Left/Right to adjust its level.

## Browser build

Install Node 22.15 or newer, the Rust WebAssembly target and the wasm-bindgen CLI matching Cargo.lock. The repository build includes Rainstrike at `/rainstrike/`.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
node tools/build-web.js
node tools/serve-web.js
```

Open [Rainstrike](http://127.0.0.1:8080/rainstrike/) in a WebGPU browser. Click or press a key to enable audio.

For a standalone build, run `node examples/rainstrike/build-web.js`. Add `--zip` with Python 3 installed to create `out/rainstrike-web.zip`. Serve the contents of `out/rainstrike-web/` together over HTTPS or localhost. Set the WASM content type to `application/wasm`. The URLs work under a subdirectory.

## Change the game

- [city.rs](city.rs) places the six districts and sets their camera angles. [quay.wgsl](quay.wgsl) draws the wet streets and water using Susuki’s lighting pass.
- [combat.rs](combat.rs) handles attack timing, parries, throws and enemy turns. [feedback.rs](feedback.rs) controls the impact effects.
- [fighters.js](fighters.js) builds the stacked poses and paired throws. After editing the generators, run `node examples/rainstrike/art.js` to rebuild the sheets.
- [sound.rs](sound.rs) plays the soundtrack and effects through the Susuki mixer. Run `python3 examples/rainstrike/foley.py` with NumPy and SciPy to regenerate the short effects.
- On macOS, `bash examples/rainstrike/package-mac.sh` creates a locally signed app.
