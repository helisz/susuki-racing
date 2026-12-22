//! A GPU renderer for sprite-stacked objects, with what a small game needs round it.
//!
//! - `assets`: loads the folder `tools/export.js` and `tools/make-sprites.js` write, and packs the atlas.
//! - `scene`: objects, flat sprites, wind, pushers and the camera; turns what is in view into instances.
//! - `render`: draws the instances: slices, lamps, lighting, effects, and the blit to a window.
//! - `effects`: CPU particles. `sprites`: flat sprite sheets.
//! - `collide`: circles and boxes that cannot be walked through, and arc queries for a swing.
//! - `files`: reads from the disk, or from one pack in memory (what a browser build carries).
//! - `level`: a scene's still objects, ground and wind as a JSON file, with named places and walls for a game.
//! - `save`: a game's progress as versioned JSON, with a backup: files on native targets, local storage in a browser.
//! - `pad`: gamepads.
//! - `sound`: clips, music, and wind and rain that follow the scene's weather.
//! - `tiles`: a ground layer painted from a sheet of pixel-art tiles: paths, floors, markings.
//! - `ui`: rectangles, bars, text and menus in the picture's own pixels.
//! - `cinematic`: direct the camera and actors in a running scene, with timed cues and a score.
//! - `app`: a window, an off-screen benchmark and the picture comparison, to run a scene with.
//!
//! The engine knows no game. `src/main.rs` is its own viewer (the city and two test scenes); `examples/field` is
//! a small game built on it.

pub mod app;
pub mod assets;
pub mod cinematic;
pub mod collide;
pub mod effects;
pub mod files;
pub mod level;
pub mod pad;
pub mod render;
#[doc = include_str!("../docs/saves.md")]
pub mod save;
pub mod scene;
pub mod sound;
pub mod sprites;
pub mod tiles;
pub mod ui;
