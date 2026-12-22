# In-game cutscenes

## Start a sequence

Keep an optional [Sequence](../src/cinematic.rs) in the game. Return its
mutable reference from `Play::sequence` until `Play::finish_sequence` removes
it. Games without a sequence use the existing defaults. The window and
`--bench` both advance the clock. A sequence started in the game update
draws at time zero, then dispatches cues on the next step.

Build tracks once when the shot starts. The easing on each key determines
how the value approaches it. Times are in seconds.

```rust
use susuki::cinematic::{Ease, Sequence, Track};

let clock = Sequence::new(3.0).cue(1.1, "chime");
let turn = Track::new(0.0)
    .at(1.1, 0.75, Ease::Smooth)
    .at(1.8, 0.75, Ease::Hold)
    .at(3.0, 0.0, Ease::Smooth);
// In Play::direct, use shot.camera.angle += turn.sample(shot.time).
```

## Direct a frame

`Play::direct` receives a fresh `Shot` with the camera the game would have had,
`Play::camera` and `Play::tilt` included. Change `shot.camera` to move it for this
frame: the game's own camera is not touched, so it is where it was when the shot ends.
Rotation is in radians, tilt in degrees and shake in art pixels.

- `shot.actor(scene, i)` hides the original stack and returns an editable copy.
  Resolve the index each frame if your game reorders objects. Repeated edits
  use the same copy. Its animation keeps the scene's time and phase.
  Change its transform, paint or shadow. Set `actor.frame = Some(i)` to hold
  a body frame and its moving parts together. Set it to `None` to resume.
- `shot.spawn(object)` adds a temporary stack animated on sequence time.
  Both kinds of actors are culled at their drawn position.
- `shot.hide(i)` hides an original.
- `shot.hide_world = true` hides all original stacks, flat sprites and particles.
  The ground and lights remain visible. Individual bindings apply to stacks.

An actor is an `Object` like any other: give it an `opacity`, a `tint`, a `pitch` or a `roll`.
A held `frame` is for an object with an fps; a tilted actor keeps its shadow.

The copies disappear after drawing. They leave collision, the spatial index
and game state untouched. Moving a copy does not move an attached light.

## Control playback and hand off

The default policy stops gameplay and input, hides the HUD and keeps ambient
motion running. Configure `gameplay`, `input`, `hud` and `ambient` independently.
Space or gamepad secondary requests a skip with input locked. With gameplay
and input enabled, call `skip()` from the game. Set `skippable = false` to
ignore skips. The game can always request `cancel()`. After a lock, release
held controls to use them again. New inputs work immediately.

`pause(true)` stops the sequence clock. `seek(t)` moves past cues at or before
t. Rewinding allows later cues to fire again. The runner sends crossed cues
to `Play::cue` in time order, including simultaneous events in authored order.
Skip and cancel discard pending cues.

`Play::finish_sequence` runs once before the next gameplay picture. Apply
persistent changes for `Completed` and `Skipped` there so both reach the same
destination. For `Cancelled`, restore any state your callbacks changed.
Seeking and cancellation do not undo gameplay changes or saves.

## Optional soundtrack

Use `Sequence::new(3.0).with_score(include_bytes!("intro.pcm"))` and return
true from `Play::has_sound`. Supply raw stereo PCM16 little-endian at 44.1 kHz.
The runner follows the clock, resynchronizes after a seek, and releases the
score on every exit. Music and weather remain independent. The browser needs
a user gesture to enable sound. The bench can record the mix with `--wav`.
The score follows `Play::pace` during recording, changing speed and pitch together.

## See one run

`cargo run --release --example lab -- --bench --scene cutscene` plays a cutscene over a small scene and prints
PASS or FAIL; without `--bench` it opens a window, where Space skips it. Its code is `Cutscene` in
`examples/lab/main.rs`. A game with its own `main` (not `app`) gets cutscenes by calling `Scene::emit_directed`
in place of `Scene::emit_with`.
