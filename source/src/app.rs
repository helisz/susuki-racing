//! Runs a scene: in a window, off-screen for timings (`--bench`), or object by object against the reference
//! pictures (`--compare`). A program gives `run` a function that builds its scene, and with it, if it is a game,
//! something that implements `Play`.

use crate::assets::{self, Assets};
use crate::cinematic::{End, Lens, Policy, Sequence, Shot};
use crate::files;
use crate::pad::{PadState, Pads};
use crate::render::{self, Extras, Globals, Instance, Renderer, SpriteInstance, Stage, Views, MAX_LIGHTS, MAX_PUSHERS, PASSES};
use crate::sound::Sound;
use crate::scene::{Camera, Options, Pattern, Scene};
use crate::sprites;
use crate::ui::{Ui, UiInput, View};
use std::{collections::HashSet, path::PathBuf, sync::Arc};
use web_time::Instant;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};

pub const SQUASH: f32 = 0.75;
/// The camera's tilt that goes with `SQUASH`, in degrees above the ground: about 48.6.
pub fn default_tilt() -> f32 {
    SQUASH.asin().to_degrees()
}
/// How steeply the camera looks down, as the two numbers drawing needs: how much the ground is squashed up the
/// screen, and how many px a slice is lifted above the one below. `tilt` is in degrees above the ground: 90 looks
/// straight down (ground not squashed, slices not lifted, so only roofs are seen), lower shows more of the sides.
/// At the default tilt these are `SQUASH` and 1, the skill's own view; heights keep the same share of extra lift at
/// every tilt.
pub fn tilted(tilt: f32) -> (f32, f32) {
    if (tilt - default_tilt()).abs() < 0.01 {
        return (SQUASH, 1.0);
    }
    let a = tilt.clamp(MIN_TILT, 90.0).to_radians();
    (a.sin(), a.cos() / (1.0 - SQUASH * SQUASH).sqrt())
}
/// The lowest the camera goes: nearly a side view. Below about 25 only sides are seen, and the ground is a thin band.
pub const MIN_TILT: f32 = 10.0;

/// The options every program run by `run` takes. A program's help is its own first lines followed by this.
pub const OPTIONS: &str = "\
  --bench           draw frames off-screen and print timings
  --compare         draw each object as the skill's viewer does, save out/<id>-<n>.png and count differing pixels
  --scene NAME      which of the program's scenes to run
  --script          window, in a game: let the script or the stand-in player play instead of the keys
  --count N         objects in the scene, where the scene takes a number
  --sprites DIR     folder holding sprites.json (default: <assets>/sprites if it exists)
  --wav FILE        --bench, in a game with sound: write what would be heard to this file
  --video FILE      --bench: film the run at 60 frames a second, every px --shot-scale px large, without loss (needs
                    ffmpeg). The camera then moves smoothly, for which 1 px on each side of the picture is cut off
  --mute            start with the sound off. In a window M turns it on and off
  --tilt DEG        how steeply the camera looks down, in degrees above the ground (default 48.6, or what the scene asks for; 90 is straight
                    down, 25 the lowest). In a window T and G change it
  --day T           hold the time of day at T: 0 midnight, 0.25 sunrise, 0.5 noon, 0.75 sunset. In a window N
                    runs the day forward
  --rain X          rain, 0 to 1; --fog X: fog, 0 to 1. In a window B goes through clear, rain, fog and both
  --dither NAME     how light and fog fade: noise, fine (a 4 x 4 pattern) or coarse (2 x 2). In a window P goes
                    through them. Without it the game decides
  --light-steps N   steps of brightness in a light, 2 to 16
  --shadow-edge N   px either side of a ground shadow's edge that are dithered, 0 (a hard edge) to 3. Without it the
                    game decides
  --ui NAME         field: show this screen from the start, for pictures: title, pause, options,
                    controls, won or lost
  --pack FILE       write the assets, levels/ and music/ into one file for a browser build (see tools/build-web.js)
  --turn DEG        --bench with a still or following camera: turn the camera, which otherwise looks straight on
  --look X,Y        the same: move the camera this many world px from where it would be
  --no-shake        --bench: keep the camera steady when a hit lands
  --size WxH        low-res picture size for --bench (default 960x540)
  --fit             --bench: make the picture big enough to hold the whole world, so every object is in view
  --frames N        frames to draw (in a window: quit after N frames). --bench draws 300 by default; a game runs
                    until its script or stand-in player is through (at most 3000), and --frames N stops it early
  --shot FILE       save the last frame as a PNG
  --shot-frame N    --bench: save frame N (counted from 1) instead of the last one, and keep going
  --shot-scale N    make every pixel of that PNG N x N pixels (default 1)
  --scale N         window: screen pixels per picture pixel
  --no-vsync        window: do not wait for the display
  --hidden          window: keep it invisible (for testing the window path)
  --bottom-up       emit slices bottom first instead of top first
  --no-light        skip lighting and halos
  --assets DIR      folder written by tools/export.js and tools/make-sprites.js (default: the game's own, or assets)

Window keys: WASD or arrows move, Q/E turn, 1-4 pixel size, 0 zoom out, Space auto camera, T/G tilt, N time of day, B weather, P dither, M sound, L lighting, O outline, Esc quit.
Gamepad: left stick or d-pad moves, right stick turns and tilts the camera, A/X or the right trigger is the first
action, B or a bumper the second, Y, a press of the right stick and the left trigger a game's three skills, Start
starts again.
In a game: WASD or arrows run (as seen on screen, however the camera is turned), J or the left mouse button and
Space or Shift act, F or the right mouse button is a skill, Q/E turn the camera, which follows the player, R starts again.
Where the camera is fixed (the field), Q and E are skills and R acts like Space. 1-4, 0, L, O, P and Esc as above.";

pub struct Args {
    pub bench: bool,
    pub compare: bool,
    pub fit: bool,
    pub hidden: bool,
    pub vsync: bool,
    pub top_first: bool,
    pub lit: bool,
    /// `--scene NAME`: the program decides what the names are.
    pub scene: Option<String>,
    pub sway_object: String,
    pub sprites: Option<PathBuf>,
    pub shot_scale: u32,
    pub look: [f32; 2],
    pub particles: usize,
    pub shake: bool,
    pub count: Option<usize>,
    pub turn: f32,
    pub tilt: Option<f32>,
    pub day: Option<f32>,
    /// `--ui NAME`: the screen a game should show from the start (its business which there are), for pictures.
    pub ui: Option<String>,
    pub rain: Option<f32>,
    pub fog: Option<f32>,
    pub dither: Option<Pattern>,
    pub light_steps: Option<f32>,
    /// `--shadow-edge N`: `Scene::shadow_edge`.
    pub shadow_edge: Option<f32>,
    pub wav: Option<PathBuf>,
    pub video: Option<PathBuf>,
    pub mute: bool,
    pub frames: Option<usize>,
    pub size: (u32, u32),
    /// `--size` was given: it then goes before the size a game asks for with `Setup::size`.
    pub size_given: bool,
    pub scale: Option<f32>,
    pub shot: Option<PathBuf>,
    pub shot_frame: Option<usize>,
    pub script: bool,
    /// The game's assets folder: `--assets DIR`, or the one the program names.
    pub assets: PathBuf,
    /// Packs loaded before `assets`, in this order: empty unless the program started with `main_with`.
    pub shared: Vec<PathBuf>,
    /// `--level FILE` and `--save-level FILE`: what they mean is the program's business.
    pub level: Option<PathBuf>,
    pub save_level: Option<PathBuf>,
    /// `--pack FILE`: write the assets and levels/ into one pack for a browser build, and stop.
    pub pack: Option<PathBuf>,
}

impl Args {
    /// What the flags say about the time of day, the weather and the light goes before what the scene says.
    fn set_up(&self, scene: &mut Scene) {
        if let Some(day) = self.day {
            (scene.day, scene.day_secs) = (Some(day), 0.0);
        }
        scene.weather.rain = self.rain.unwrap_or(scene.weather.rain);
        scene.weather.fog = self.fog.unwrap_or(scene.weather.fog);
        scene.dither.pattern = self.dither.unwrap_or(scene.dither.pattern);
        scene.dither.steps = self.light_steps.unwrap_or(scene.dither.steps);
        scene.shadow_edge = self.shadow_edge.unwrap_or(scene.shadow_edge);
    }
}

/// The assets folder of a program that names none of its own.
const SHARED: &str = "assets";

pub fn parse_args(help: &str) -> Result<Args, String> {
    parse(std::env::args().skip(1), help)
}

/// The same from any list of arguments.
pub fn parse(list: impl Iterator<Item = String>, help: &str) -> Result<Args, String> {
    parse_in(SHARED, list, help)
}

/// The same for a game whose assets are in `dir` unless `--assets` says otherwise.
pub fn parse_in(dir: &str, list: impl Iterator<Item = String>, help: &str) -> Result<Args, String> {
    parse_with(&[dir], list, help)
}

/// The same for a game that loads several packs (`main_with`): the last of `dirs` is the game's own folder, the one
/// `--assets` replaces; those before it end up in `Args::shared`.
pub fn parse_with(dirs: &[&str], list: impl Iterator<Item = String>, help: &str) -> Result<Args, String> {
    let (dir, shared) = dirs.split_last().ok_or("no assets folder was named")?;
    let mut a = Args {
        bench: false,
        compare: false,
        fit: false,
        hidden: false,
        vsync: true,
        top_first: true,
        lit: true,
        scene: None,
        sway_object: "car".to_string(),
        sprites: None,
        shot_scale: 1,
        look: [0.0, 0.0],
        particles: 0,
        shake: true,
        count: None,
        turn: 0.0,
        tilt: None,
        day: None,
        ui: None,
        rain: None,
        fog: None,
        dither: None,
        light_steps: None,
        shadow_edge: None,
        wav: None,
        video: None,
        mute: false,
        frames: None,
        size: (960, 540),
        size_given: false,
        scale: None,
        shot: None,
        shot_frame: None,
        script: false,
        assets: PathBuf::from(dir),
        shared: shared.iter().map(PathBuf::from).collect(),
        level: None,
        save_level: None,
        pack: None,
    };
    let mut it = list;
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--bench" => a.bench = true,
            "--compare" => a.compare = true,
            "--fit" => a.fit = true,
            "--hidden" => a.hidden = true,
            "--no-vsync" => a.vsync = false,
            "--bottom-up" => a.top_first = false,
            "--no-light" => a.lit = false,
            "--no-shake" => a.shake = false,
            "--mute" => a.mute = true,
            "--video" => a.video = Some(PathBuf::from(value("--video")?)),
            "--wav" => a.wav = Some(PathBuf::from(value("--wav")?)),
            "--script" => a.script = true,
            "--shot-frame" => a.shot_frame = Some(value("--shot-frame")?.parse().map_err(|_| "--shot-frame needs a number")?),
            "--particles" => a.particles = value("--particles")?.parse().map_err(|_| "--particles needs a number")?,
            "--count" => a.count = Some(value("--count")?.parse().map_err(|_| "--count needs a number")?),
            "--sway-object" => a.sway_object = value("--sway-object")?,
            "--turn" => a.turn = value("--turn")?.parse().map_err(|_| "--turn needs a number of degrees")?,
            "--tilt" => a.tilt = Some(value("--tilt")?.parse::<f32>().map_err(|_| "--tilt needs a number of degrees")?.clamp(MIN_TILT, 90.0)),
            "--day" => a.day = Some(value("--day")?.parse::<f32>().map_err(|_| "--day needs a number from 0 to 1")?.rem_euclid(1.0)),
            "--rain" => a.rain = Some(value("--rain")?.parse::<f32>().map_err(|_| "--rain needs a number from 0 to 1")?.clamp(0.0, 1.0)),
            "--fog" => a.fog = Some(value("--fog")?.parse::<f32>().map_err(|_| "--fog needs a number from 0 to 1")?.clamp(0.0, 1.0)),
            "--dither" => {
                a.dither = Some(match value("--dither")?.as_str() {
                    "noise" => Pattern::Noise,
                    "fine" => Pattern::Fine,
                    "coarse" => Pattern::Coarse,
                    _ => return Err("--dither needs noise, fine or coarse".to_string()),
                })
            }
            "--light-steps" => a.light_steps = Some(value("--light-steps")?.parse::<f32>().map_err(|_| "--light-steps needs a number")?.clamp(2.0, 16.0)),
            "--shadow-edge" => a.shadow_edge = Some(value("--shadow-edge")?.parse::<f32>().map_err(|_| "--shadow-edge needs a number from 0 to 3")?.clamp(0.0, 3.0)),
            "--scene" => a.scene = Some(value("--scene")?),
            "--frames" => a.frames = Some(value("--frames")?.parse().map_err(|_| "--frames needs a number")?),
            "--scale" => a.scale = Some(value("--scale")?.parse().map_err(|_| "--scale needs a number")?),
            "--shot" => a.shot = Some(PathBuf::from(value("--shot")?)),
            "--shot-scale" => a.shot_scale = value("--shot-scale")?.parse::<u32>().map_err(|_| "--shot-scale needs a number")?.clamp(1, 16),
            "--look" => {
                let v = value("--look")?;
                let (x, y) = v.split_once(',').ok_or("--look needs X,Y, for example 40,-20")?;
                a.look = [x.parse().map_err(|_| "--look needs X,Y")?, y.parse().map_err(|_| "--look needs X,Y")?];
            }
            "--sprites" => a.sprites = Some(PathBuf::from(value("--sprites")?)),
            "--assets" => a.assets = PathBuf::from(value("--assets")?),
            "--ui" => a.ui = Some(value("--ui")?),
            "--pack" => a.pack = Some(PathBuf::from(value("--pack")?)),
            "--level" => a.level = Some(PathBuf::from(value("--level")?)),
            "--save-level" => a.save_level = Some(PathBuf::from(value("--save-level")?)),
            "--size" => {
                let v = value("--size")?;
                let (w, h) = v.split_once('x').ok_or("--size needs WxH, for example 960x540")?;
                a.size = (w.parse().map_err(|_| "--size needs WxH")?, h.parse().map_err(|_| "--size needs WxH")?);
                a.size_given = true;
            }
            "--help" | "-h" => return Err(help.to_string()),
            other => return Err(format!("unknown option {other}\n\n{help}")),
        }
    }
    Ok(a)
}

/// What the keys ask for this frame.
#[derive(Clone, Copy, Default)]
pub struct Keys {
    /// Right and down as seen on screen, each -1..1.
    pub mv: [f32; 2],
    /// J or the left mouse button was pressed since the last frame.
    pub primary: bool,
    /// Space or Shift was pressed since the last frame.
    pub secondary: bool,
    /// Either Shift key is held.
    pub sprint: bool,
    /// A game's three skills, pressed since the last frame: Q; E; F or the right mouse button. Q and E only in a
    /// game with `Play::fixed_camera`; in others they turn the camera.
    pub skills: [bool; 3],
}

/// What a game's UI asks of the program.
#[derive(Clone, Copy, PartialEq)]
pub enum Ask {
    Nothing,
    /// Build the scene and the game afresh.
    Restart,
    /// Close the window.
    Quit,
}

/// A game that runs in a scene. The window gives it the keys; `--bench` and `--script` let it play itself.
pub trait Play {
    /// A cutscene that is running: return the same `Sequence` until `finish_sequence` is called. See docs/cinematics.md.
    fn sequence(&mut self) -> Option<&mut Sequence> { None }
    /// Called while a sequence runs, after the game's frame and before the picture is built. `shot.camera` starts as
    /// the camera the game would have had (`camera` and `tilt` included); change it, hide objects, add actors.
    fn direct(&self, _scene: &Scene, _assets: &Assets, _shot: &mut Shot) {}
    /// A cue of the sequence was passed. They come in time order. Ask for sounds here and play them in `sound`.
    fn cue(&mut self, _name: &str, _scene: &mut Scene) {}
    /// The sequence is over: drop it, and make what it showed true in the game.
    fn finish_sequence(&mut self, _end: End, _scene: &mut Scene, _assets: &Assets) {}

    /// Optional switch between a game's camera presets.
    fn toggle_view(&mut self) {}
    /// One frame with a person at the keys.
    fn update(&mut self, scene: &mut Scene, assets: &Assets, keys: &Keys, cam_angle: f32, dt: f32);
    /// One frame played by the game's own script or stand-in player.
    fn auto(&mut self, scene: &mut Scene, assets: &Assets, cam_angle: f32, dt: f32);
    /// The script or stand-in player is through.
    fn done(&self) -> bool;
    /// Prints what the script or stand-in player saw; false when a check failed. `cut`: the run was stopped by
    /// `--frames`, not by the game.
    fn report(&self, cut: bool) -> bool;
    /// What the camera follows.
    fn focus(&self) -> [f32; 2];
    /// The game is lost and should start again.
    fn lost(&self) -> bool {
        false
    }
    /// Draws the game's UI for this frame (health, menus) and takes what was pressed in it. Called every frame
    /// after `update`, also while paused.
    fn ui(&mut self, _ui: &mut Ui, _input: &UiInput) -> Ask {
        Ask::Nothing
    }
    /// Draw the UI at the window's resolution, over the stretched picture, instead of into the picture: text and
    /// shapes are then as sharp as the screen, however coarse the picture is. Asked every frame with the window's
    /// size in screen px and the screen px one picture px is; `None` (the default) keeps the UI in the picture.
    /// `Some(k)` makes one UI px `k` screen px, and then, in `ui`:
    /// - `Ui::size` is the window's size divided by `k`, and the UI covers the whole window, also the bars beside a
    ///   picture that does not fill it. `Ui::picture` says where the picture is and `Ui::over` still finds a place
    ///   in the world;
    /// - text at scale 1 is `k` screen px to the font px. Give a whole number, or letters come out uneven:
    ///   `(window[1] / 360.0).floor().max(1.0)` keeps the UI about 360 px tall in any window;
    /// - `UiInput::pointer` is in the same UI px, anywhere in the window.
    /// `--bench --shot` shows such a UI as a window `--shot-scale` screen px to the picture px would. `--video`, and
    /// `--shot` in a window, save the picture alone, without it.
    fn hud_scale(&self, _window: [f32; 2], _picture_scale: f32) -> Option<f32> {
        None
    }
    /// The game has menus of its own: Escape and a gamepad's Start go to `ui` as `back` and do not quit or restart.
    fn has_menu(&self) -> bool {
        false
    }
    /// The camera follows the player but cannot be turned or tilted. That leaves Q and E for the first two skills, and R
    /// does what Space does instead of starting again.
    fn fixed_camera(&self) -> bool {
        false
    }
    /// The game's own camera: where it looks in the world and how it is turned, in radians. Asked every frame after
    /// `update` or `auto`, in a window and under `--bench`. `None` (the default) leaves the camera to the engine,
    /// which follows `focus` and lets the keys turn it. A camera given here is not smoothed, not kept inside the
    /// world (`Setup::keep_in`), and `--turn` and `--look` do not move it.
    fn camera(&self) -> Option<([f32; 2], f32)> {
        None
    }
    /// The game's own tilt: degrees above the ground the camera looks down from this frame, as `Setup::tilt`
    /// (`tilted` says what that does to the picture). `None` leaves it to `Setup::tilt` and the T and G keys.
    /// `--tilt` goes before it.
    fn tilt(&self) -> Option<f32> {
        None
    }
    /// The frame, after the scene has put its objects and sprites in it and before it is drawn: add instances and
    /// sprites that are in no `Scene`, take some out, sort them, or change what the shaders are told (a game's
    /// own light shader reads its numbers from `Globals`). Called for every frame that is drawn, also while paused; a
    /// frame the window cannot show (its surface was lost) is not drawn.
    fn frame(&mut self, _frame: &mut Frame) {}
    /// The game draws a pass of its own into the frame: `pass` is then called.
    fn has_pass(&self) -> bool {
        false
    }
    /// The game's own drawing, with its own pipelines, into what the engine draws into: called at `Stage::Scene`
    /// (colour, info and depth are there, the light is still to come) and at `Stage::Picture` (the finished
    /// picture, before the UI). See `Renderer::draw_with`. Only if `has_pass` is true.
    fn pass(&mut self, _stage: Stage, _encoder: &mut wgpu::CommandEncoder, _views: &Views) {}
    /// `--bench` only: how fast time goes, 1 as usual, less for slow motion.
    fn pace(&self) -> f32 {
        1.0
    }
    /// Everything stands still: the scene is not stepped and `update` is not called.
    fn paused(&self) -> bool {
        false
    }
    /// The game makes sounds: without this no sound device is opened.
    fn has_sound(&self) -> bool {
        false
    }
    /// Plays this frame's sounds. Called every frame after `update`, also while paused.
    fn sound(&mut self, _scene: &Scene, _sound: &mut Sound, _cam_angle: f32) {}
    /// How the game stands, for the window's title.
    fn status(&self) -> String {
        String::new()
    }
    /// What the game holds, for the `--bench` report.
    fn stats(&self) -> String {
        String::new()
    }
}

/// A frame on its way to the GPU, for `Play::frame`.
pub struct Frame<'a> {
    pub assets: &'a Assets,
    pub scene: &'a Scene,
    /// How the frame is looked at. Another scene's objects are added with `other.emit(assets, cam, options, instances)`.
    pub cam: &'a Camera,
    pub options: &'a Options,
    /// What the shaders are told: `globals` filled it in from the scene and the camera.
    pub globals: &'a mut Globals,
    /// Ordinary slices. Slabs and opt-in shared scenery have their own buffers.
    pub instances: &'a mut Vec<Instance>,
    /// The solid flat sprites and blob shadows, and the blended ones, drawn in the order they are in.
    pub sprites: &'a mut Vec<SpriteInstance>,
    pub effects: &'a mut Vec<SpriteInstance>,
    /// For `Renderer::write_sprite_cell`, and its device and queue for a game's own buffers.
    pub renderer: &'a Renderer,
}

/// How the running sequence, if there is one, wants the frame run.
fn policy(play: &mut Option<Box<dyn Play>>) -> Option<Policy> {
    play.as_mut()?.sequence().filter(|s| s.active()).map(|s| s.policy)
}

/// Steps the running sequence: its cues, and its end. The window and `--bench` both come through here.
fn advance(play: &mut dyn Play, scene: &mut Scene, assets: &Assets, dt: f32, skip: bool) -> Option<End> {
    let seq = play.sequence().filter(|s| s.active())?;
    if skip {
        seq.skip();
    }
    let mut events = Vec::new();
    let end = seq.advance(dt as f64, |name| events.push(name));
    for name in events {
        play.cue(name, scene);
    }
    if let Some(reason) = end {
        play.finish_sequence(reason, scene, assets);
    }
    end
}

/// What the running sequence makes of this frame: `Play::direct`, given the camera the game would have had.
fn direct(play: &mut Option<Box<dyn Play>>, scene: &Scene, assets: &Assets, base: Lens) -> Option<Shot> {
    let game = play.as_mut()?;
    let time = game.sequence().filter(|s| s.active())?.time();
    let mut shot = Shot::new(time, base);
    game.direct(scene, assets, &mut shot);
    Some(shot)
}

/// A scene to run and how to look at it.
pub struct Setup {
    pub scene: Scene,
    pub play: Option<Box<dyn Play>>,
    /// With no game: the camera tours the world by itself (until a key moves it) instead of standing at the
    /// scene's focus.
    pub tour: bool,
    /// The camera never shows anything past the world's edge.
    pub keep_in: bool,
    /// Screen pixels per picture pixel in the window, unless `--scale` says otherwise.
    pub scale: f32,
    /// Degrees above the ground the camera looks down from, unless `--tilt` says otherwise: see `tilted`.
    pub tilt: f32,
    /// The game's own ground and colour functions for the light pass, as WGSL source like `shaders/default.wgsl`
    /// (`Renderer::with_lighting`). Read once, when the program starts: a new start keeps the first.
    pub lighting: Option<String>,
    /// A picture of a fixed size in px, whatever the window's: it is drawn as large as fits, a whole number of
    /// screen px to the px if the window is larger, with bars beside it. The 0 to 4 keys and `scale` then do
    /// nothing. Without it the picture is the window's size divided by `scale`. Under `--bench`, `--size` goes
    /// before it. Read once, like `lighting`.
    pub size: Option<(u32, u32)>,
}

impl Setup {
    pub fn new(scene: Scene) -> Setup {
        Setup { scene, play: None, tour: false, keep_in: false, scale: 2.0, tilt: default_tilt(), lighting: None, size: None }
    }
}

/// Builds the scene the arguments ask for. Called again when a game starts again.
pub type Make<'a> = &'a dyn Fn(&Args, &Assets) -> Result<Setup, String>;

/// A camera middle on whole px: a game's camera glides after the player, and between whole px every object would
/// snap to the picture's pixels at a different moment and the scene would shimmer.
pub fn whole(c: [f32; 2]) -> [f32; 2] {
    [c[0].round(), c[1].round()]
}

/// Moves a camera's middle toward `to`: nine tenths of the way in a quarter of a second.
pub fn follow(center: &mut [f32; 2], to: [f32; 2], dt: f32) {
    let k = 1.0 - (-9.0 * dt).exp();
    center[0] += (to[0] - center[0]) * k;
    center[1] += (to[1] - center[1]) * k;
}

/// Screen px to the picture px at which a picture of a fixed size is drawn in a window: as large as fits, and a
/// whole number when the window is at least as large as the picture.
pub fn fit(picture: (u32, u32), window: (u32, u32)) -> f32 {
    let by = (window.0 as f32 / picture.0.max(1) as f32).min(window.1 as f32 / picture.1.max(1) as f32);
    if by >= 1.0 { by.floor() } else { by.max(1e-3) }
}

/// A camera middle moved, if need be, to where its picture shows nothing past the world's edge. Where the world is
/// narrower than the picture it is the middle of the world. `view` is the picture's size in px.
pub fn keep_in(center: [f32; 2], view: [f32; 2], angle: f32, squash: f32, world: [f32; 2]) -> [f32; 2] {
    let (c, s) = (angle.cos().abs(), angle.sin().abs());
    // half the ground the picture shows, along the world's x and y
    let (hw, hh) = (view[0] * 0.5, view[1] * 0.5 / squash);
    let half = [hw * c + hh * s, hw * s + hh * c];
    [0, 1].map(|k| if world[k] > 2.0 * half[k] { center[k].clamp(half[k], world[k] - half[k]) } else { world[k] * 0.5 })
}

/// Everything the shaders are told about a frame.
pub fn globals(assets: &Assets, scene: &Scene, cam: &Camera, lit: bool, outline: bool) -> Globals {
    let light = 315f32.to_radians();
    let mut blink = [[0f32; 4]; 128];
    for (n, b) in assets.blinks.iter().enumerate() {
        blink[n * 2] = [b.off[0] as f32, b.off[1] as f32, b.off[2] as f32, b.on];
        blink[n * 2 + 1] = [b.period, b.phase, 0.0, 0.0];
    }
    let (pitch, block) = scene.streets.as_ref().map_or(([1.0, 1.0], [0.0, 0.0]), |s| (s.pitch, s.block));
    let (ground, ground2) = match &scene.meadow {
        Some(m) => ([2.0, m.swing, m.swing_len, m.half], [m.yard[0], m.yard[1], m.yard_r, 0.0]),
        None => ([scene.streets.is_some() as u32 as f32, pitch[0], pitch[1], 0.0], [block[0], block[1], 0.0, 0.0]),
    };
    let bg = assets.background;
    let wind = &scene.wind;
    let len = (wind.dir[0] * wind.dir[0] + wind.dir[1] * wind.dir[1]).sqrt().max(1e-6);
    let mut pushers = [[0f32; 4]; MAX_PUSHERS];
    for (to, p) in pushers.iter_mut().zip(&scene.pushers) {
        *to = [p.pos[0], p.pos[1], p.radius.max(1e-3), p.strength];
    }
    // the time of day, and the lights nearest the middle of the picture
    let sky = scene.sky();
    let dark = sky.map_or(0.0, |s| s.dark);
    let mut lights = [[0f32; 4]; MAX_LIGHTS];
    let mut light_col = [[0f32; 4]; MAX_LIGHTS];
    let mut count = 0;
    if lit && dark > 0.0 {
        let far = |l: &crate::scene::Light| (l.pos[0] - cam.center[0]).powi(2) + (l.pos[1] - cam.center[1]).powi(2);
        let mut nearest: Vec<&crate::scene::Light> = scene.lights.iter().collect();
        if nearest.len() > MAX_LIGHTS {
            nearest.sort_by(|a, b| far(a).total_cmp(&far(b)));
        }
        for l in nearest.into_iter().take(MAX_LIGHTS) {
            lights[count] = [l.pos[0], l.pos[1], l.radius.max(1.0), (l.strength * dark).clamp(0.0, 1.0)];
            light_col[count] = [l.colour[0], l.colour[1], l.colour[2], 0.0];
            count += 1;
        }
    }
    let (mul, add) = sky.map_or(([1.0; 3], [0.0; 3]), |s| (s.mul, s.add));
    Globals {
        grade_mul: [mul[0], mul[1], mul[2], sky.is_some() as u32 as f32],
        grade_add: [add[0], add[1], add[2], count as f32],
        lights,
        light_col,
        water: scene.meadow.as_ref().and_then(|m| m.stream).map_or([0.0; 4], |s| [s.y, s.swing, s.swing_len.max(1.0), s.half]),
        weather: [scene.weather.rain.clamp(0.0, 1.0), scene.weather.fog.clamp(0.0, 1.0), [0.0, 4.0, 2.0][scene.dither.pattern as usize], scene.dither.steps.clamp(2.0, 16.0)],
        view: [cam.view[0], cam.view[1], cam.squash, 0.0],
        cam: [cam.center[0], cam.center[1], cam.angle.cos(), cam.angle.sin()],
        shake: [cam.shake[0].round(), cam.shake[1].round(), 0.0, 0.0],
        light: [light.sin(), -light.cos(), outline as u32 as f32, lit as u32 as f32],
        ground,
        ground2,
        bg: [bg[0] as f32, bg[1] as f32, bg[2] as f32, 255.0],
        world: [scene.world[0], scene.world[1], 0.0, 0.0],
        wind: [wind.dir[0] / len, wind.dir[1] / len, wind.strength.clamp(0.0, 1.0), scene.time],
        wind2: [wind.gust_len, wind.gust_speed, scene.pushers.len().min(MAX_PUSHERS) as f32, 0.0],
        pushers,
        blink,
        // the renderer fills these in from the map it was given: see `Renderer::set_tiles`
        tiles: [0.0; 4],
        tiles2: [0.0; 4],
        shadow: [scene.shadow_edge.clamp(0.0, 3.0).round(), 0.0, 0.0, 0.0],
    }
}

/// The camera's slow tour of a world: a wide loop round the middle while turning.
fn tour(scene: &Scene, t: f32) -> ([f32; 2], f32) {
    let (w, h) = (scene.world[0], scene.world[1]);
    ([w * 0.5 + (t * 0.05).cos() * w * 0.3, h * 0.5 + (t * 0.037).sin() * h * 0.3], t * 0.1)
}

/// A renderer with no window.
pub fn headless(assets: &Assets, size: (u32, u32)) -> Result<Renderer, String> {
    headless_lit(assets, size, None)
}

/// A renderer with no window and, if given, a game's own light shader (`Setup::lighting`).
pub fn headless_lit(assets: &Assets, size: (u32, u32), lighting: Option<&str>) -> Result<Renderer, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let (adapter, device, queue) = pollster::block_on(render::open_gpu(&instance, None))?;
    let info = adapter.get_info();
    println!("adapter: {} ({:?})", info.name, info.backend);
    match lighting {
        Some(lighting) => Renderer::with_lighting(&adapter, device, queue, assets, None, size, lighting),
        None => Renderer::new(&adapter, device, queue, assets, None, size),
    }
}

/// Draws a frame, with the game's own pass in it if it has one.
fn draw(renderer: &mut Renderer, play: &mut Option<Box<dyn Play>>, globals: &Globals, instances: &[Instance], solid: &[SpriteInstance], effects: &[SpriteInstance], window: Option<(&wgpu::TextureView, bool)>) {
    match play.as_mut().filter(|play| play.has_pass()) {
        Some(play) => renderer.draw_with(globals, instances, solid, effects, window, &mut |stage, encoder, views| play.pass(stage, encoder, views)),
        None => renderer.draw(globals, instances, solid, effects, window),
    }
}

fn mean(v: &[f32]) -> f32 {
    v.iter().sum::<f32>() / v.len().max(1) as f32
}

fn bench(args: &Args, assets: &Assets, make: Make) -> Result<(), String> {
    let Setup { mut scene, mut play, tour: touring, keep_in: kept, tilt, lighting, size, .. } = make(args, assets)?;
    args.set_up(&mut scene);
    let mut renderer = headless_lit(assets, if args.size_given { args.size } else { size.unwrap_or(args.size) }, lighting.as_deref())?;
    if args.fit {
        let want = (scene.world[0].ceil() as u32 + 64, (scene.world[1] * SQUASH).ceil() as u32 + 320);
        renderer.resize(want);
        if renderer.size() != want {
            println!("note: the whole world needs {} x {}, this adapter stops at {}", want.0, want.1, renderer.max_size);
        }
    }
    let (w, h) = renderer.size();
    let mut tilt = args.tilt.unwrap_or(tilt);
    let (mut squash, mut spacing) = tilted(tilt);
    let mut opts = Options { spacing, top_first: args.top_first };
    // a game runs until its script is through, unless told how long
    let frames = args.frames.unwrap_or(if play.is_some() { 3000 } else { 300 });
    let warm = 20.min(frames / 2);
    let mut follower = scene.focus;
    let mut played = Vec::new();
    let mut ui = Ui::default();
    let mut sound = Sound::default();
    if args.wav.is_some() {
        sound.record();
    }
    let mut film = args.video.as_ref().map(|path| Film::new(path, (w, h), args.shot_scale.max(1))).transpose()?;
    let mut instances: Vec<Instance> = Vec::new();
    let (mut solid, mut effects): (Vec<SpriteInstance>, Vec<SpriteInstance>) = (Vec::new(), Vec::new());
    let mut extras = Extras::default();
    let (mut build, mut send, mut total, mut seen, mut drawn) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut flat, mut particles) = (Vec::new(), Vec::new());
    let mut passes = [0f32; PASSES];
    let mut pass_frames = 0;
    // the game's UI is drawn at the window's resolution, this many screen px to the UI px
    let mut hud = None;

    for n in 0..frames {
        let pace = play.as_ref().map_or(1.0, |play| play.pace());
        let dt = pace / 60.0;
        // a cutscene may stop the game, the scene's own motion or both
        let control = policy(&mut play);
        if control.is_none_or(|p| p.ambient) {
            scene.update(dt);
        }
        if let Some(play) = &mut play {
            let t = Instant::now();
            if control.is_none_or(|p| p.gameplay) {
                play.auto(&mut scene, assets, args.turn.to_radians(), dt);
            }
            // the score is recorded for the stretch about to be stepped
            if args.wav.is_some() {
                sound.sync_score(play.sequence(), pace);
            }
            if control.is_some() && advance(play.as_mut(), &mut scene, assets, dt, false).is_some_and(|end| end != End::Cancelled) {
                follower = play.focus();
            }
            if args.wav.is_some() {
                play.sound(&scene, &mut sound, args.turn.to_radians());
                sound.tick(1.0 / 60.0);
                sound.advance(1.0 / 60.0);
            }
            played.push(t.elapsed().as_secs_f32() * 1e3);
            if let (None, Some(asked)) = (args.tilt, play.tilt()) {
                tilt = asked;
                (squash, spacing) = tilted(tilt);
                opts.spacing = spacing;
            }
            follow(&mut follower, play.focus(), 1.0 / 60.0);
            if kept {
                follower = keep_in(follower, [w as f32, h as f32], args.turn.to_radians(), squash, scene.world);
            }
        }
        let directed = play.as_ref().and_then(|play| play.camera());
        // how far the camera really is from the whole px the picture is drawn at
        let mut beside = [0.0, 0.0];
        let (center, angle) = if let Some((at, angle)) = directed {
            let drawn = whole(at);
            let (d, (s, c)) = ([at[0] - drawn[0], at[1] - drawn[1]], angle.sin_cos());
            beside = [d[0] * c - d[1] * s, (d[0] * s + d[1] * c) * squash];
            (drawn, angle)
        } else if args.fit {
            ([scene.world[0] * 0.5, scene.world[1] * 0.5 - 100.0], 0.0)
        } else if play.is_some() {
            (whole([follower[0] + args.look[0], follower[1] + args.look[1]]), args.turn.to_radians())
        } else if !touring {
            // a still camera, so pictures saved at different times show only what the scene moves
            ([scene.focus[0] + args.look[0], scene.focus[1] + args.look[1]], args.turn.to_radians())
        } else {
            tour(&scene, scene.time * 4.0)
        };
        // a cutscene has the last word on the camera, for this frame only
        let base = Lens { center, angle, tilt, shake: if args.shake { scene.shake.offset } else { [0.0, 0.0] } };
        let directing = direct(&mut play, &scene, assets, base);
        let Lens { center, angle, tilt: lens_tilt, shake } = directing.as_ref().map_or(base, |s| s.camera);
        let (squash, spacing) = if directing.is_some() { tilted(lens_tilt) } else { (squash, spacing) };
        let opts = Options { spacing, ..opts };
        if directing.is_some() {
            beside = [0.0, 0.0];
        }
        let cam = Camera { center, angle, view: [w as f32, h as f32], squash, shake };
        let t0 = Instant::now();
        let in_view = scene.emit_directed(assets, &cam, &opts, directing.as_ref(), &mut instances, &mut extras);
        let flat_seen = if directing.as_ref().is_some_and(|s| s.hide_world) {
            solid.clear();
            effects.clear();
            extras.sprites.clear();
            (0, 0)
        } else {
            scene.emit_sprites_with(assets, &cam, &mut solid, &mut effects, &mut extras)
        };
        let t1 = Instant::now();
        if policy(&mut play).is_some_and(|p| !p.hud) {
            hud = None;
            renderer.set_ui(&[]);
            renderer.set_hud(&[], ui.size);
        } else if let Some(play) = &mut play {
            // a UI at the window's resolution is drawn as a window --shot-scale screen px to the px would show it
            let zoom = args.shot_scale.max(1) as f32;
            hud = play.hud_scale([cam.view[0] * zoom, cam.view[1] * zoom], zoom).filter(|k| k.is_finite() && *k > 0.0);
            match hud {
                Some(k) => ui.clear_screen([cam.view[0] * zoom, cam.view[1] * zoom], k, [0.0, 0.0, cam.view[0] * zoom, cam.view[1] * zoom], zoom),
                None => ui.clear(cam.view),
            }
            ui.view = View { center, angle, squash, rise: spacing };
            play.ui(&mut ui, &UiInput { dt: 1.0 / 60.0, ..UiInput::default() });
            match hud {
                Some(_) => {
                    renderer.set_ui(&[]);
                    renderer.set_hud(&ui.quads, ui.size);
                }
                None => {
                    renderer.set_hud(&[], ui.size);
                    renderer.set_ui(&ui.quads);
                }
            }
        }
        renderer.set_extras(&extras);
        renderer.set_tiles(scene.tiles.as_ref())?;
        let mut told = globals(assets, &scene, &cam, args.lit, true);
        if let Some(play) = &mut play {
            play.frame(&mut Frame { assets, scene: &scene, cam: &cam, options: &opts, globals: &mut told, instances: &mut instances, sprites: &mut solid, effects: &mut effects, renderer: &renderer });
        }
        draw(&mut renderer, &mut play, &told, &instances, &solid, &effects, None);
        let t_sent = Instant::now();
        renderer.wait();
        let t2 = Instant::now();
        if let (Some(path), true) = (&args.shot, args.shot_frame == Some(n + 1)) {
            shot(path, &mut renderer, hud.is_some(), args.shot_scale)?;
            println!("saved {} (frame {})", path.display(), n + 1);
        }
        if n == 0 && film.is_some() && hud.is_some() {
            println!("note: --video films the picture alone, without the UI this game draws at the window's resolution (Play::hud_scale). --shot shows it.");
        }
        if let Some(film) = &mut film {
            film.add(&renderer.read_picture(), beside)?;
        }
        let over = args.frames.is_none() && directing.is_none() && play.as_ref().is_some_and(|play| play.done());
        if n < warm && !over {
            continue;
        }
        build.push((t1 - t0).as_secs_f32() * 1e3);
        send.push((t_sent - t1).as_secs_f32() * 1e3);
        total.push((t2 - t0).as_secs_f32() * 1e3);
        seen.push(in_view as f32);
        drawn.push((instances.len() + extras.slices()) as f32);
        flat.push(flat_seen.0 as f32);
        particles.push(flat_seen.1 as f32);
        if let Some(p) = renderer.pass_times() {
            for i in 0..PASSES {
                passes[i] += p[i];
            }
            pass_frames += 1;
        }
        if over {
            break;
        }
    }
    if let Some(film) = film {
        println!("saved {}", film.end()?);
    }
    if let Some(path) = &args.wav {
        sound.save(path)?;
        println!("saved {}", path.display());
    }
    let mut sorted = total.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let pick = |q: f32| sorted[((sorted.len() - 1) as f32 * q) as usize];
    println!("scene: {} objects, {} slices stored, atlas {} x {}", scene.objects.len(), assets.slice_count, assets::ATLAS_W, assets.atlas_h);
    println!("picture: {w} x {h} px, slices {} first, lighting {}", if args.top_first { "top" } else { "bottom" }, if args.lit { "on" } else { "off" });
    let (shared, bytes) = extras.shared();
    if shared > 0 {
        println!("scenery in final frame: {shared} shared slices, {bytes} bytes uploaded");
        if let Some(n) = extras.shared_ended() {
            let after = scene.objects.len() - n;
            println!("sharing ended at object {n} ({}): it and the {} stored after it are drawn the ordinary way", assets.defs[scene.objects[n].def].id, after - 1);
        }
    }
    println!("in view: {:.0} objects, {:.0} slices drawn per frame", mean(&seen), mean(&drawn));
    if !scene.sprites.is_empty() || mean(&particles) > 0.0 {
        println!(
            "flat sprites: {} sheets, {} sprites ({:.0} in view), {:.0} particles in view per frame, {} alive at the end",
            assets.sprites.sheets.len(), scene.sprites.len(), mean(&flat), mean(&particles), scene.effects.particles.len()
        );
    }
    if let Some(play) = &play {
        println!("game: {}; game step (CPU):  {:.3} ms a frame", play.stats(), mean(&played));
    }
    println!("build slice list (CPU):  {:.3} ms", mean(&build));
    println!("upload and submit (CPU):  {:.3} ms", mean(&send));
    println!("whole frame, CPU then GPU, waiting for the GPU to finish:  mean {:.3} ms, median {:.3} ms, worst 1% {:.3} ms  ({:.0} frames a second)",
        mean(&total), pick(0.5), pick(0.99), 1e3 / mean(&total));
    if pass_frames > 0 {
        let p = passes.map(|v| v / pass_frames as f32);
        let fx = if p[4] > 0.0 { format!(", effects {:.3} ms", p[4]) } else { String::new() };
        println!("GPU passes:  slices {:.3} ms, lamps {:.3} ms, spread {:.3} ms, light {:.3} ms{fx}  (sum {:.3} ms)", p[0], p[1], p[2], p[3], p.iter().sum::<f32>());
    } else {
        println!("GPU passes: this adapter has no timestamp queries");
    }
    if let (Some(path), None) = (&args.shot, args.shot_frame) {
        shot(path, &mut renderer, hud.is_some(), args.shot_scale)?;
        println!("saved {}", path.display());
    }
    if let Some(play) = &play {
        if !play.report(args.frames.is_some()) {
            return Err("a check failed".to_string());
        }
    }
    Ok(())
}

/// Saves the last frame drawn: the picture with every px `scale` x `scale`, or, for a game whose UI is drawn at
/// the window's resolution, what a window `scale` screen px to the px would show.
fn shot(path: &std::path::Path, renderer: &mut Renderer, hud: bool, scale: u32) -> Result<(), String> {
    if hud {
        let (rgba, w, h) = renderer.read_screen(scale);
        return render::write_png(path, &rgba, w, h);
    }
    let (w, h) = renderer.size();
    save_shot(path, &renderer.read_picture(), w, h, scale)
}

/// A video on its way to ffmpeg.
struct Film {
    ffmpeg: std::process::Child,
    path: String,
    size: (usize, usize),
    scale: usize,
    frame: Vec<u8>,
}

impl Film {
    fn new(path: &std::path::Path, (w, h): (u32, u32), scale: u32) -> Result<Film, String> {
        if w < 3 || h < 3 {
            return Err("--video needs a larger picture".to_string());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let size = format!("{}x{}", (w - 2) * scale, (h - 2) * scale);
        let ffmpeg = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba", "-s", &size, "-r", "60", "-i", "-"])
            .args(["-c:v", "libx264rgb", "-crf", "0", "-preset", "ultrafast"])
            .arg(path)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("--video needs ffmpeg: {e}"))?;
        Ok(Film { ffmpeg, path: path.display().to_string(), size: (w as usize, h as usize), scale: scale as usize, frame: Vec::new() })
    }

    /// `beside` is how far, in px, the camera is right of and below where the picture was drawn from.
    fn add(&mut self, picture: &[u8], beside: [f32; 2]) -> Result<(), String> {
        use std::io::Write;
        let ((w, h), s) = (self.size, self.scale);
        let [x0, y0] = beside.map(|b| (((1.0 + b) * s as f32).round().max(0.0) as usize).min(2 * s));
        self.frame.clear();
        for y in 0..(h - 2) * s {
            let row = (y + y0) / s * w;
            if y > 0 && (y + y0) % s != 0 {
                // the same row of px again
                let n = (w - 2) * s * 4;
                self.frame.extend_from_within(self.frame.len() - n..);
                continue;
            }
            for x in 0..(w - 2) * s {
                let i = (row + (x + x0) / s) * 4;
                self.frame.extend_from_slice(&picture[i..i + 4]);
            }
        }
        self.ffmpeg.stdin.as_mut().ok_or("ffmpeg takes no pictures")?.write_all(&self.frame).map_err(|e| format!("ffmpeg stopped: {e}"))
    }

    fn end(mut self) -> Result<String, String> {
        drop(self.ffmpeg.stdin.take());
        let how = self.ffmpeg.wait().map_err(|e| e.to_string())?;
        if how.success() { Ok(self.path) } else { Err(format!("ffmpeg failed: {how}")) }
    }
}

/// Saves a picture with every pixel made `scale` x `scale` pixels, so small things can be looked at.
pub fn save_shot(path: &std::path::Path, rgba: &[u8], w: u32, h: u32, scale: u32) -> Result<(), String> {
    if scale <= 1 {
        return render::write_png(path, rgba, w, h);
    }
    let mut big = Vec::with_capacity((w * h * scale * scale * 4) as usize);
    for y in 0..h * scale {
        for x in 0..w * scale {
            let i = ((y / scale * w + x / scale) * 4) as usize;
            big.extend_from_slice(&rgba[i..i + 4]);
        }
    }
    render::write_png(path, &big, w * scale, h * scale)
}

fn compare(args: &Args, assets: &Assets) -> Result<(), String> {
    let mut renderer = headless(assets, (64, 64))?;
    let opts = Options { spacing: 1.0, top_first: args.top_first };
    let mut instances = Vec::new();
    println!("{:<12} {:>5} {:>6} {:>9} {:>12} {:>12}", "object", "turn", "time", "pixels", "not equal", "off by > 2");
    let (mut worst, mut sum) = (0usize, 0usize);
    for def in &assets.defs {
        let v = def.view;
        renderer.resize((v, v));
        for (n, r) in assets.refs.iter().enumerate() {
            // camera at the world's origin, so the object lands on the viewer's pixel
            let pos = [def.pos[0] - v as f32 * 0.5, (def.pos[1] - v as f32 * 0.5) / SQUASH];
            let index = assets.def(&def.id).unwrap();
            let scene = Scene::single(index, pos, r.turn.to_radians(), r.t);
            let cam = Camera { center: [0.0, 0.0], angle: 0.0, view: [v as f32, v as f32], squash: SQUASH, shake: [0.0, 0.0] };
            scene.emit(assets, &cam, &opts, &mut instances);
            renderer.draw(&globals(assets, &scene, &cam, true, true), &instances, &[], &[], None);
            let got = renderer.read_picture();
            render::write_png(&PathBuf::from(format!("out/{}-{n}.png", def.id)), &got, v, v)?;
            let (want, rw, rh) = assets::read_png(&assets.dirs[def.pack].join(format!("ref/{}-{n}.png", def.id)))?;
            if (rw, rh) != (v, v) {
                return Err(format!("ref/{}-{n}.png is {rw} x {rh}, expected {v} x {v}", def.id));
            }
            let (mut any, mut far) = (0, 0);
            for (a, b) in got.chunks(4).zip(want.chunks(4)) {
                let d = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap();
                any += (d > 0) as usize;
                far += (d > 2) as usize;
            }
            println!("{:<12} {:>5} {:>6} {:>9} {:>12} {:>12}", def.id, r.turn, r.t, v * v, any, far);
            worst = worst.max(far);
            sum += far;
        }
    }
    println!("pictures saved in out/. {sum} pixels in all differ by more than 2 levels (most in one picture: {worst}).");
    Ok(())
}

/// The keys, the mouse button and the stick directions that are held. A cutscene that locks the controls lets go of
/// them all, and what was held through it does nothing until it is let go and pressed again: a stick pushed one way
/// stays ignored that way, while anything new works at once.
#[derive(Default)]
struct Held {
    keys: HashSet<KeyCode>,
    mouse_down: bool,
    blocked: [f32; 4],
}

impl Held {
    /// A key went down. False for a key that is already held, and for the repeats of one let go of by a lock.
    fn press(&mut self, code: KeyCode, repeat: bool, ui: &mut UiInput) -> bool {
        if repeat && !self.keys.contains(&code) {
            return false;
        }
        // held down, these go on: a slider moves along
        match code {
            KeyCode::ArrowLeft | KeyCode::KeyA => ui.left = true,
            KeyCode::ArrowRight | KeyCode::KeyD => ui.right = true,
            _ => {}
        }
        self.keys.insert(code)
    }

    fn filter(&mut self, mut pad: PadState, locked: bool) -> PadState {
        if locked {
            self.keys.clear();
            self.mouse_down = false;
        }
        let [x, y] = &mut pad.mv;
        for (axis, blocked) in [x, y, &mut pad.spin, &mut pad.tilt].into_iter().zip(&mut self.blocked) {
            // a stick can go from one side to the other between two polls without reading zero
            if locked || *axis * *blocked > 0.0 {
                *blocked = *axis;
                *axis = 0.0;
            } else {
                *blocked = 0.0;
            }
        }
        pad
    }
}

struct Demo {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: Renderer,
    scene: Scene,
    /// The game, if the scene has one; without it the keys move the camera.
    play: Option<Box<dyn Play>>,
    /// The game plays itself instead of taking the keys (`--script`).
    script: bool,
    keep_in: bool,
    /// The picture's size, if the game asked for one (`Setup::size`).
    fixed: Option<(u32, u32)>,
    /// Primary, secondary and start again were pressed since the last frame.
    pressed: [bool; 3],
    skills: [bool; 3],
    pads: Pads,
    sound: Sound,
    /// There may be sound: the game has some and somebody is there to hear it.
    audible: bool,
    ui: Ui,
    /// What was pressed for the UI since the last frame.
    ui_in: UiInput,
    /// Where the mouse is in the window, in screen px.
    cursor: Option<[f32; 2]>,
    /// The game asked to close the window.
    quit: bool,
    instances: Vec<Instance>,
    extras: Extras,
    solid: Vec<SpriteInstance>,
    effects: Vec<SpriteInstance>,
    held: Held,
    center: [f32; 2],
    angle: f32,
    /// Degrees above the ground the camera looks down from.
    tilt: f32,
    auto: bool,
    lit: bool,
    outline: bool,
    scale: f32,
    last: Instant,
    frame: usize,
    /// Since the title was last written: frames, build ms.
    tally: (usize, f32, Instant),
    gpu_ms: f32,
}

/// A window and the GPU that draws into it.
struct Gpu {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

struct App<'a> {
    title: String,
    args: Args,
    assets: Assets,
    make: Make<'a>,
    demo: Option<Demo>,
    error: Option<String>,
    /// A browser hands over its GPU later, not at once: it is put here when it comes.
    #[cfg(target_arch = "wasm32")]
    waiting: std::rc::Rc<std::cell::RefCell<Option<Result<Gpu, String>>>>,
}

impl App<'_> {
    fn window(&self, event_loop: &ActiveEventLoop) -> Result<(Arc<Window>, wgpu::Instance, wgpu::Surface<'static>), String> {
        let attrs = Window::default_attributes().with_title(&self.title);
        #[cfg(not(target_arch = "wasm32"))]
        let attrs = attrs.with_inner_size(winit::dpi::PhysicalSize::new(1600, 900)).with_visible(!self.args.hidden);
        // in a browser the window is the page's canvas called "game"; the page gives it its size
        #[cfg(target_arch = "wasm32")]
        let attrs = {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesExtWebSys;
            let canvas = web_sys::window()
                .and_then(|w| w.document())
                .and_then(|d| d.get_element_by_id("game"))
                .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
                .ok_or("the page has no canvas called game")?;
            attrs.with_canvas(Some(canvas))
        };
        let window = Arc::new(event_loop.create_window(attrs).map_err(|e| e.to_string())?);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).map_err(|e| e.to_string())?;
        Ok((window, instance, surface))
    }

    fn open(&self, gpu: Gpu) -> Result<Demo, String> {
        let Gpu { window, surface, adapter, device, queue } = gpu;
        let size = window.inner_size();
        let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).ok_or("the adapter cannot draw to this window")?;
        // slice colours are stored as plain bytes, so the window must not apply a second gamma curve
        let formats = surface.get_capabilities(&adapter).formats;
        config.format = formats.iter().copied().find(|f| f.remove_srgb_suffix() == *f).unwrap_or(config.format);
        config.present_mode = if self.args.vsync || cfg!(target_arch = "wasm32") { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync };
        surface.configure(&device, &config);
        let info = adapter.get_info();
        println!("adapter: {} ({:?}), window format {:?}", info.name, info.backend, config.format);
        let Setup { mut scene, play, tour, keep_in, scale, tilt, lighting, size } = (self.make)(&self.args, &self.assets)?;
        let renderer = match &lighting {
            Some(lighting) => Renderer::with_lighting(&adapter, device, queue, &self.assets, Some(config.format), (64, 64), lighting)?,
            None => Renderer::new(&adapter, device, queue, &self.assets, Some(config.format), (64, 64))?,
        };
        self.args.set_up(&mut scene);
        let now = Instant::now();
        let mut sound = Sound::default();
        sound.mute(self.args.mute);
        let audible = !self.args.hidden && play.as_ref().is_some_and(|play| play.has_sound());
        Ok(Demo {
            sound,
            audible,
            window,
            surface,
            config,
            renderer,
            center: scene.focus,
            scene,
            script: self.args.script && play.is_some(),
            play,
            keep_in,
            fixed: size,
            pressed: [false; 3],
            skills: [false; 3],
            pads: Pads::new(),
            ui: Ui::default(),
            ui_in: UiInput::default(),
            cursor: None,
            quit: false,
            instances: Vec::new(),
            extras: Extras::default(),
            solid: Vec::new(),
            effects: Vec::new(),
            held: Held::default(),
            angle: 0.0,
            tilt: self.args.tilt.unwrap_or(tilt),
            auto: tour,
            lit: self.args.lit,
            outline: true,
            scale: self.args.scale.unwrap_or(scale).max(0.1),
            last: now,
            frame: 0,
            tally: (0, 0.0, now),
            gpu_ms: 0.0,
        })
    }
}

impl Demo {
    fn frame(&mut self, title: &str, assets: &Assets, args: &Args, make: Make) {
        let top_first = args.top_first;
        let now = Instant::now();
        // the script counts frames of 1/60 s, however fast the window really draws them
        let dt = if self.script { 1.0 / 60.0 } else { (now - self.last).as_secs_f32().min(0.1) };
        self.last = now;
        let frozen = !self.script && self.play.as_ref().is_some_and(|play| play.paused());
        let has_menu = !self.script && self.play.as_ref().is_some_and(|play| play.has_menu());
        // a cutscene may stop the game, the scene's own motion, the controls or all of them
        let control = policy(&mut self.play);
        let locked = control.is_some_and(|p| !p.input);
        if control.is_none_or(|p| p.ambient) {
            self.scene.update(if frozen { 0.0 } else { dt });
        }

        // a gamepad does what the keys do, and both may be used at once
        let pad = self.held.filter(self.pads.poll(), locked);
        let held = |k: KeyCode| self.held.keys.contains(&k) as i32 as f32;
        let (mx, my) = (
            (held(KeyCode::KeyD) + held(KeyCode::ArrowRight) - held(KeyCode::KeyA) - held(KeyCode::ArrowLeft) + pad.mv[0]).clamp(-1.0, 1.0),
            (held(KeyCode::KeyS) + held(KeyCode::ArrowDown) - held(KeyCode::KeyW) - held(KeyCode::ArrowUp) + pad.mv[1]).clamp(-1.0, 1.0),
        );
        let sprint = held(KeyCode::ShiftLeft) + held(KeyCode::ShiftRight) > 0.0;
        let still = locked || self.play.as_ref().is_some_and(|play| play.fixed_camera());
        let spin = if still { 0.0 } else { (held(KeyCode::KeyE) - held(KeyCode::KeyQ) + pad.spin).clamp(-1.0, 1.0) };
        if !still {
            self.tilt = (self.tilt + (held(KeyCode::KeyT) - held(KeyCode::KeyG) + pad.tilt).clamp(-1.0, 1.0) * 25.0 * dt).clamp(MIN_TILT, 90.0);
        }
        self.pressed = [self.pressed[0] || pad.primary, self.pressed[1] || pad.secondary, self.pressed[2] || (pad.restart && !has_menu)];
        let mut skills = std::mem::take(&mut self.skills);
        for (skill, pad) in skills.iter_mut().zip(pad.skills) {
            *skill |= pad;
        }
        let mut ui_in = std::mem::take(&mut self.ui_in);
        ui_in.up |= pad.up;
        ui_in.down |= pad.down;
        ui_in.left |= pad.left;
        ui_in.right |= pad.right;
        ui_in.held = self.held.mouse_down;
        ui_in.dt = dt;
        ui_in.accept |= pad.primary;
        ui_in.back |= pad.restart;
        let (squash, _) = tilted(self.tilt);
        if self.held.keys.contains(&KeyCode::KeyN) {
            // a day in ten seconds while N is held
            self.scene.day = Some((self.scene.day.unwrap_or(0.75) + dt / 10.0).rem_euclid(1.0));
        }
        if mx != 0.0 || my != 0.0 || spin != 0.0 {
            self.auto = false;
        }
        let [primary, secondary, again] = std::mem::take(&mut self.pressed);
        // with the controls locked, Space (or the pad's secondary) asks to skip the cutscene and nothing reaches the UI
        let skip = locked && secondary && !self.script;
        if locked {
            ui_in = UiInput { dt, ..UiInput::default() };
        }
        // start again: when asked, and when the game says it is lost
        if control.is_none() && !self.script && self.play.as_ref().is_some_and(|play| again || play.lost()) {
            if let Ok(Setup { mut scene, play: Some(play), .. }) = make(args, assets) {
                // the day goes on over a new start
                (scene.day, scene.day_secs) = (self.scene.day.or(scene.day), if args.day.is_some() { 0.0 } else { scene.day_secs });
                scene.weather = self.scene.weather;
                scene.dither = self.scene.dither;
                (self.scene, self.play) = (scene, Some(play));
            }
        }
        // the game says where the camera is
        let mut directed = false;
        if let Some(play) = &mut self.play {
            // the keys drive the player, as seen on screen, and the camera goes after them
            self.angle += spin * 1.5 * dt;
            if frozen && !self.script || control.is_some_and(|p| !p.gameplay) {
            } else if self.script {
                play.auto(&mut self.scene, assets, self.angle, dt);
            } else if locked {
                play.update(&mut self.scene, assets, &Keys::default(), self.angle, dt);
            } else {
                play.update(&mut self.scene, assets, &Keys { mv: [mx, my], primary, secondary, sprint, skills }, self.angle, dt);
            }
            if !frozen && control.is_some() {
                if let Some(end) = advance(play.as_mut(), &mut self.scene, assets, dt, skip) {
                    // the camera does not glide back from where the cutscene left it
                    if end != End::Cancelled {
                        self.center = play.focus();
                    }
                }
            }
            if self.audible {
                self.sound.sync_score(play.sequence(), if frozen { 0.0 } else { 1.0 });
                play.sound(&self.scene, &mut self.sound, self.angle);
                self.sound.tick(dt);
            }
            follow(&mut self.center, play.focus(), dt);
            if let Some((at, angle)) = play.camera() {
                (self.center, self.angle, directed) = (at, angle, true);
            }
            if let (None, Some(tilt)) = (args.tilt, play.tilt()) {
                self.tilt = tilt.clamp(MIN_TILT, 90.0);
            }
        } else if self.auto {
            (self.center, self.angle) = tour(&self.scene, self.scene.time);
        } else {
            // keys move the camera along the screen, whatever way the world is turned
            let (c, s) = (self.angle.cos(), self.angle.sin());
            let step = 360.0 * dt / self.scale.min(2.0);
            self.center[0] += (mx * c + my / squash * s) * step;
            self.center[1] += (-mx * s + my / squash * c) * step;
            self.angle += spin * dt;
        }

        // the game may have tilted the camera
        let (squash, spacing) = tilted(self.tilt);
        // The picture is the largest that fits the window at a whole `scale` screen px to the px, drawn in the
        // middle of it: stretched over the whole window, some columns of px would come out narrower than others.
        // A picture of a fixed size is drawn as large as fits.
        let scale = self.fixed.map_or(self.scale, |fixed| fit(fixed, (self.config.width, self.config.height)));
        let size = self.fixed.unwrap_or((((self.config.width as f32 / scale).floor() as u32).max(1), ((self.config.height as f32 / scale).floor() as u32).max(1)));
        self.renderer.resize(size);
        let (w, h) = self.renderer.size();
        let on_screen = [(w as f32 * scale).min(self.config.width as f32), (h as f32 * scale).min(self.config.height as f32)];
        let corner = [((self.config.width as f32 - on_screen[0]) * 0.5).floor(), ((self.config.height as f32 - on_screen[1]) * 0.5).floor()];
        self.renderer.blit_area = Some([corner[0], corner[1], on_screen[0], on_screen[1]]);
        if self.keep_in && !directed {
            self.center = keep_in(self.center, [w as f32, h as f32], self.angle, squash, self.scene.world);
        }
        let center = if self.play.is_some() { whole(self.center) } else { self.center };
        // a cutscene has the last word on the camera, for this frame only: the game's own camera is not moved
        let base = Lens { center, angle: self.angle, tilt: self.tilt, shake: self.scene.shake.offset };
        let directing = direct(&mut self.play, &self.scene, assets, base);
        let Lens { center, angle, tilt, shake } = directing.as_ref().map_or(base, |s| s.camera);
        let (squash, spacing) = if directing.is_some() { tilted(tilt.clamp(MIN_TILT, 90.0)) } else { (squash, spacing) };
        let cam = Camera { center, angle, view: [w as f32, h as f32], squash, shake };
        let t0 = Instant::now();
        let seen = self.scene.emit_directed(assets, &cam, &Options { spacing, top_first }, directing.as_ref(), &mut self.instances, &mut self.extras);
        if directing.as_ref().is_some_and(|s| s.hide_world) {
            self.solid.clear();
            self.effects.clear();
            self.extras.sprites.clear();
        } else {
            self.scene.emit_sprites_with(assets, &cam, &mut self.solid, &mut self.effects, &mut self.extras);
        }
        let build = t0.elapsed().as_secs_f32() * 1e3;

        // the game's UI, over the picture; the mouse is given in the picture's px. A cutscene may ask for none
        if policy(&mut self.play).is_some_and(|p| !p.hud) {
            self.renderer.set_ui(&[]);
            self.renderer.set_hud(&[], self.ui.size);
        } else if let Some(play) = &mut self.play {
            let window = [self.config.width as f32, self.config.height as f32];
            let hud = play.hud_scale(window, scale).filter(|k| k.is_finite() && *k > 0.0);
            if let Some(k) = hud {
                // a UI at the window's resolution: it covers the whole window, and the mouse is given in its px
                ui_in.pointer = self.cursor.map(|c| [c[0] / k, c[1] / k]);
                self.ui.clear_screen(window, k, [corner[0], corner[1], on_screen[0], on_screen[1]], scale);
            } else {
                ui_in.pointer = self.cursor.map(|c| [(c[0] - corner[0]) / scale, (c[1] - corner[1]) / scale]).filter(|p| p[0] >= 0.0 && p[1] >= 0.0 && p[0] < w as f32 && p[1] < h as f32);
                self.ui.clear([w as f32, h as f32]);
            }
            self.ui.view = View { center, angle, squash, rise: spacing };
            match play.ui(&mut self.ui, &if self.script { UiInput { dt, ..UiInput::default() } } else { ui_in }) {
                Ask::Restart => self.pressed[2] = true,
                Ask::Quit => self.quit = true,
                Ask::Nothing => {}
            }
            if hud.is_some() {
                self.renderer.set_ui(&[]);
                self.renderer.set_hud(&self.ui.quads, self.ui.size);
            } else {
                self.renderer.set_hud(&[], self.ui.size);
                self.renderer.set_ui(&self.ui.quads);
            }
        }
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.renderer.device, &self.config);
                return;
            }
            _ => return,
        };
        let view = texture.texture.create_view(&Default::default());
        self.renderer.set_extras(&self.extras);
        if let Err(e) = self.renderer.set_tiles(self.scene.tiles.as_ref()) {
            eprintln!("{e}");
        }
        let mut told = globals(assets, &self.scene, &cam, self.lit, self.outline);
        if let Some(play) = &mut self.play {
            let options = Options { spacing, top_first };
            play.frame(&mut Frame { assets, scene: &self.scene, cam: &cam, options: &options, globals: &mut told, instances: &mut self.instances, sprites: &mut self.solid, effects: &mut self.effects, renderer: &self.renderer });
        }
        draw(&mut self.renderer, &mut self.play, &told, &self.instances, &self.solid, &self.effects, Some((&view, scale < 1.0)));
        self.renderer.queue.present(texture);
        self.frame += 1;
        if self.frame % 30 == 0 {
            if let Some(p) = self.renderer.pass_times() {
                self.gpu_ms = p.iter().sum();
            }
        }

        self.tally.0 += 1;
        self.tally.1 += build;
        let since = self.tally.2.elapsed().as_secs_f32();
        if since >= 0.5 {
            let n = self.tally.0 as f32;
            // the title says how a game stands
            let status = self.play.as_ref().map(|play| play.status()).filter(|s| !s.is_empty()).map_or(String::new(), |s| format!("{s} | "));
            self.window.set_title(&format!(
                "{title} | {status}{} objects, {} in view, {} slices | build {:.2} ms, GPU {:.2} ms | {:.0} fps | {} x {} px | tilt {:.0}",
                self.scene.objects.len(), seen, self.instances.len() + self.extras.slices(), self.tally.1 / n, self.gpu_ms, n / since, w, h, self.tilt
            ));
            self.tally = (0, 0.0, Instant::now());
        }
    }
}

impl ApplicationHandler for App<'_> {
    #[cfg(not(target_arch = "wasm32"))]
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.demo.is_none() {
            let opened = self.window(event_loop).and_then(|(window, instance, surface)| {
                let (adapter, device, queue) = pollster::block_on(render::open_gpu(&instance, Some(&surface)))?;
                self.open(Gpu { window, surface, adapter, device, queue })
            });
            match opened {
                Ok(d) => self.demo = Some(d),
                Err(e) => {
                    self.error = Some(e);
                    event_loop.exit();
                }
            }
        }
    }

    /// In a browser the GPU is asked for and the page goes on; when it has come the window is asked to draw, and
    /// from then on every drawn frame asks for the next.
    #[cfg(target_arch = "wasm32")]
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.demo.is_some() || self.error.is_some() {
            return;
        }
        match self.window(event_loop) {
            Ok((window, instance, surface)) => {
                let waiting = self.waiting.clone();
                wasm_bindgen_futures::spawn_local(async move {
                    let gpu = render::open_gpu(&instance, Some(&surface)).await;
                    let again = window.clone();
                    *waiting.borrow_mut() = Some(gpu.map(|(adapter, device, queue)| Gpu { window, surface, adapter, device, queue }));
                    again.request_redraw();
                });
            }
            Err(e) => {
                say(&e);
                self.error = Some(e);
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        #[cfg(target_arch = "wasm32")]
        if matches!(event, WindowEvent::RedrawRequested) {
            if let Some(gpu) = self.waiting.borrow_mut().take() {
                match gpu.and_then(|gpu| self.open(gpu)) {
                    Ok(d) => self.demo = Some(d),
                    Err(e) => {
                        say(&e);
                        self.error = Some(e);
                    }
                }
            }
            if let Some(demo) = &mut self.demo {
                // the page may have given the canvas another size
                let size = demo.window.inner_size();
                if size.width > 0 && size.height > 0 && (size.width, size.height) != (demo.config.width, demo.config.height) {
                    (demo.config.width, demo.config.height) = (size.width, size.height);
                    demo.surface.configure(&demo.renderer.device, &demo.config);
                }
                demo.frame(&self.title, &self.assets, &self.args, self.make);
                demo.window.request_redraw();
            }
            return;
        }
        let Some(demo) = &mut self.demo else { return };
        // a browser allows sound only once the page has been touched, so the device is opened at a press
        let touched = matches!(&event, WindowEvent::MouseInput { state: ElementState::Released, .. } | WindowEvent::Touch(winit::event::Touch { phase: winit::event::TouchPhase::Ended, .. }) | WindowEvent::KeyboardInput { event: winit::event::KeyEvent { state: ElementState::Pressed, .. }, .. });
        if touched && demo.audible {
            demo.sound.open();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Focused(false) => demo.held = Held::default(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                demo.pressed[0] = true;
                demo.ui_in.click = true;
                demo.held.mouse_down = true;
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => demo.held.mouse_down = false,
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => demo.skills[2] = true,
            WindowEvent::CursorMoved { position, .. } => {
                demo.cursor = Some([position.x as f32, position.y as f32]);
                demo.ui_in.moved = true;
            }
            WindowEvent::CursorLeft { .. } => demo.cursor = None,
            // a finger is the pointer with the left button held. The pointer stays where the finger left the screen:
            // a tap can start and end between two frames, and the UI must still find it over what was tapped
            WindowEvent::Touch(touch) => {
                demo.cursor = Some([touch.location.x as f32, touch.location.y as f32]);
                demo.ui_in.moved = true;
                match touch.phase {
                    winit::event::TouchPhase::Started => {
                        demo.pressed[0] = true;
                        demo.ui_in.click = true;
                        demo.held.mouse_down = true;
                    }
                    winit::event::TouchPhase::Moved => {}
                    winit::event::TouchPhase::Ended | winit::event::TouchPhase::Cancelled => demo.held.mouse_down = false,
                }
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                demo.config.width = size.width;
                demo.config.height = size.height;
                demo.surface.configure(&demo.renderer.device, &demo.config);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                if event.state == ElementState::Released {
                    demo.held.keys.remove(&code);
                    return;
                }
                if !demo.held.press(code, event.repeat, &mut demo.ui_in) {
                    return;
                }
                match code {
                    KeyCode::ArrowUp | KeyCode::KeyW => demo.ui_in.up = true,
                    KeyCode::ArrowDown | KeyCode::KeyS => demo.ui_in.down = true,
                    KeyCode::Enter | KeyCode::NumpadEnter => demo.ui_in.accept = true,
                    _ => {}
                }
                // With the controls locked by a cutscene only these work. Space alone skips: Shift and R also mean
                // "secondary" in a game, and must not end a cutscene by accident.
                if policy(&mut demo.play).is_some_and(|p| !p.input) {
                    match code {
                        KeyCode::Space => demo.pressed[1] = true,
                        KeyCode::KeyM => demo.sound.mute(!demo.sound.muted()),
                        KeyCode::Escape if !demo.play.as_ref().is_some_and(|p| p.has_menu()) => event_loop.exit(),
                        _ => {}
                    }
                    return;
                }
                let fixed = demo.play.as_ref().is_some_and(|play| play.fixed_camera());
                match code {
                    KeyCode::Escape if !demo.script && demo.play.as_ref().is_some_and(|play| play.has_menu()) => demo.ui_in.back = true,
                    KeyCode::Escape => event_loop.exit(),
                    KeyCode::KeyJ => {
                        demo.pressed[0] = true;
                        demo.ui_in.accept = true;
                    }
                    KeyCode::KeyQ if fixed => demo.skills[0] = true,
                    KeyCode::KeyE if fixed => demo.skills[1] = true,
                    KeyCode::KeyR if fixed => demo.pressed[1] = true,
                    KeyCode::KeyR => demo.pressed[2] = true,
                    KeyCode::KeyC => {
                        if let Some(play) = &mut demo.play { play.toggle_view(); }
                    }
                    KeyCode::KeyF => demo.skills[2] = true,
                    KeyCode::Space | KeyCode::ShiftLeft | KeyCode::ShiftRight if demo.play.is_some() => {
                        demo.pressed[1] = true;
                        demo.ui_in.accept |= code == KeyCode::Space;
                    }
                    KeyCode::Space => demo.auto = !demo.auto,
                    KeyCode::KeyB => {
                        let w = &mut demo.scene.weather;
                        (w.rain, w.fog) = match (w.rain > 0.0, w.fog > 0.0) {
                            (false, false) => (0.7, 0.0),
                            (true, false) => (0.0, 0.6),
                            (false, true) => (0.7, 0.6),
                            (true, true) => (0.0, 0.0),
                        };
                    }
                    KeyCode::KeyM => demo.sound.mute(!demo.sound.muted()),
                    KeyCode::KeyP => {
                        let d = &mut demo.scene.dither;
                        d.pattern = match d.pattern {
                            Pattern::Noise => Pattern::Fine,
                            Pattern::Fine => Pattern::Coarse,
                            Pattern::Coarse => Pattern::Noise,
                        };
                    }
                    KeyCode::KeyL => demo.lit = !demo.lit,
                    KeyCode::KeyO => demo.outline = !demo.outline,
                    KeyCode::Digit1 => demo.scale = 1.0,
                    KeyCode::Digit2 => demo.scale = 2.0,
                    KeyCode::Digit3 => demo.scale = 3.0,
                    KeyCode::Digit4 => demo.scale = 4.0,
                    KeyCode::Digit0 => demo.scale = 0.5,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if event_loop.exiting() {
            return;
        }
        let Some(demo) = &mut self.demo else { return };
        demo.frame(&self.title, &self.assets, &self.args, self.make);
        if demo.quit {
            event_loop.exit();
            return;
        }
        if self.args.frames.is_some_and(|n| demo.frame >= n) {
            if let Some(path) = &self.args.shot {
                let (w, h) = demo.renderer.size();
                self.error = save_shot(path, &demo.renderer.read_picture(), w, h, self.args.shot_scale).err();
            }
            println!("drew {} frames in the window", demo.frame);
            if demo.script && demo.play.as_ref().is_some_and(|play| !play.report(true)) {
                self.error = Some("a check failed".to_string());
            }
            event_loop.exit();
        }
    }
}

/// Runs the program: reads the arguments, loads the assets, then compares, benchmarks or opens a window.
///
/// - `title`: the window's title. `help`: what `--help` prints.
/// - `needs_sprites`: whether the scene asked for cannot do without flat sprites. If so and there is no sprite art
///   (no `--sprites` and none in the assets), stand-in sheets are drawn into out/sprites and used.
/// - `make`: builds the scene.
pub fn run(title: &str, help: &str, needs_sprites: &dyn Fn(&Args) -> bool, make: Make) -> Result<(), String> {
    run_in(SHARED, title, help, needs_sprites, make)
}

/// The flat sprites to use: those `--sprites` names, or else the shared ones when the assets folder has none.
/// A game with several packs gets the sprites of every pack that has some (`assets::load_packs`): none is named.
fn sprite_dir(args: &Args) -> Option<PathBuf> {
    if !args.shared.is_empty() {
        return args.sprites.clone();
    }
    let shared = std::path::Path::new(SHARED).join("sprites");
    let none = !files::is_file(&args.assets.join("sprites/sprites.json"));
    args.sprites.clone().or_else(|| (none && files::is_file(&shared.join("sprites.json"))).then_some(shared))
}

/// Every pack the program loads, in order: the shared ones, then the game's own folder.
fn packs(args: &Args) -> Vec<&std::path::Path> {
    args.shared.iter().chain([&args.assets]).map(|p| p.as_path()).collect()
}

/// Loads the packs `args` names as one set of assets.
fn load(args: &Args, sprites: Option<&std::path::Path>) -> Result<Assets, String> {
    assets::load_packs(&packs(args), sprites)
}

/// `run` for a game whose assets are in `dir` unless `--assets` says otherwise.
pub fn run_in(dir: &str, title: &str, help: &str, needs_sprites: &dyn Fn(&Args) -> bool, make: Make) -> Result<(), String> {
    run_with(&[dir], title, help, needs_sprites, make)
}

/// `run` for a game that loads several packs as one: see `main_with`.
pub fn run_with(dirs: &[&str], title: &str, help: &str, needs_sprites: &dyn Fn(&Args) -> bool, make: Make) -> Result<(), String> {
    let args = parse_with(dirs, std::env::args().skip(1), help)?;
    let mut sprite_dir = sprite_dir(&args);
    if let Some(to) = &args.pack {
        // of every pack what loading reads: its objects, its sheets and its sprites (or the sprites named instead)
        let mut from = Vec::new();
        for dir in packs(&args) {
            from.extend([dir.join("objects.json"), dir.join("sheets"), dir.join("tiles")]);
            if sprite_dir.is_none() {
                from.push(dir.join("sprites"));
            }
        }
        from.extend(sprite_dir.clone());
        from.extend([PathBuf::from("levels"), PathBuf::from("music")]);
        let n = crate::files::write_pack(&from.iter().map(|p| p.as_path()).collect::<Vec<_>>(), to)?;
        println!("{n} files packed into {}", to.display());
        return Ok(());
    }
    if needs_sprites(&args) && sprite_dir.is_none() && !packs(&args).iter().any(|dir| dir.join("sprites/sprites.json").is_file()) {
        let dir = PathBuf::from("out/sprites");
        sprites::write_placeholders(&dir)?;
        println!("no sprite art yet: using stand-in sheets drawn into {}", dir.display());
        sprite_dir = Some(dir);
    }
    let assets = load(&args, sprite_dir.as_deref())?;
    if args.compare {
        return compare(&args, &assets);
    }
    if args.bench {
        return bench(&args, &assets, make);
    }
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    event_loop.set_control_flow(ControlFlow::Poll);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut app = App { title: title.to_string(), args, assets, make, demo: None, error: None };
        event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
        app.error.map_or(Ok(()), Err)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (event_loop, assets, make, title);
        Err("in a browser, start with app::web".to_string())
    }
}

/// Says what went wrong where a browser shows it: in the console, and in the page's element called "status".
#[cfg(target_arch = "wasm32")]
fn say(text: &str) {
    web_sys::console::error_1(&text.into());
    if let Some(e) = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id("status")) {
        e.set_text_content(Some(text));
    }
}

/// Runs the program in a browser page, in its canvas called "game". `pack` holds the assets and levels
/// (`--pack` writes one). What follows the page's address is read as arguments: `?day=0.5&rain=1` is
/// `--day 0.5 --rain 1`.
#[cfg(target_arch = "wasm32")]
pub fn web(title: &str, pack: &[u8], make: Make<'static>) {
    web_in(SHARED, title, pack, make);
}

/// `web` for a game that starts with `main_in`: `dir` is the same folder.
#[cfg(target_arch = "wasm32")]
pub fn web_in(dir: &str, title: &str, pack: &[u8], make: Make<'static>) {
    web_with(&[dir], title, pack, make);
}

/// `web` for a game that starts with `main_with`: `dirs` are the same folders, and `pack` (which the game's own
/// `--pack` wrote) holds them all.
#[cfg(target_arch = "wasm32")]
pub fn web_with(dirs: &[&str], title: &str, pack: &[u8], make: Make<'static>) {
    let dirs: Vec<String> = dirs.iter().map(|d| d.to_string()).collect();
    console_error_panic_hook::set_once();
    let start = || -> Result<(), String> {
        crate::files::mount(pack)?;
        let query = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
        let mut list = Vec::new();
        for pair in query.trim_start_matches('?').split('&').filter(|p| !p.is_empty()) {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            list.push(format!("--{key}"));
            if !value.is_empty() {
                list.push(value.to_string());
            }
        }
        let args = parse_with(&dirs.iter().map(|d| d.as_str()).collect::<Vec<_>>(), list.into_iter(), "")?;
        let assets = load(&args, sprite_dir(&args).as_deref())?;
        let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
        let app = App { title: title.to_string(), args, assets, make, demo: None, error: None, waiting: Default::default() };
        use winit::platform::web::EventLoopExtWebSys;
        event_loop.spawn_app(app);
        Ok(())
    };
    if let Err(e) = start() {
        say(&e);
    }
}

/// `run`, then exits: with code 1 and the error printed if there was one.
pub fn main(title: &str, help: &str, needs_sprites: &dyn Fn(&Args) -> bool, make: Make) {
    main_in(SHARED, title, help, needs_sprites, make);
}

/// `main` for a game with objects of its own: its assets are in `dir` (written by `tools/export.js --out`) unless
/// `--assets` says otherwise. Without flat sprites there, those in `assets/sprites` are used.
pub fn main_in(dir: &str, title: &str, help: &str, needs_sprites: &dyn Fn(&Args) -> bool, make: Make) {
    main_with(&[dir], title, help, needs_sprites, make);
}

/// `main` for a game that loads several packs as one set of assets, for example
/// `app::main_with(&["assets", "examples/NAME/assets"], ...)`: the shared objects, then a folder that holds only the
/// game's own (written by `tools/export.js --out examples/NAME/assets --over assets` from the game's pages alone).
///
/// The objects of the first pack keep the indices they have without the second, and the flat sprites of every pack
/// that has some are loaded the same way. An id may be in one pack only, unless the later pack was exported with
/// `--replace ID` to draw its object in the other's place: `assets::load_packs` has the rules. The last folder is the
/// game's own, the one `--assets` replaces; `--pack` packs all of them for `web_with`.
pub fn main_with(dirs: &[&str], title: &str, help: &str, needs_sprites: &dyn Fn(&Args) -> bool, make: Make) {
    if let Err(e) = run_with(dirs, title, help, needs_sprites, make) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_controls_do_not_block_new_actions_after_a_shot() {
        let mut held = Held::default();
        let mut ui = UiInput::default();
        assert!(held.press(KeyCode::KeyA, false, &mut ui));
        held.mouse_down = true;
        let pad = PadState { mv: [0., -1.], spin: 1., ..PadState::default() };
        held.filter(pad, true);

        let mut ui = UiInput::default();
        assert!(!held.press(KeyCode::KeyA, true, &mut ui));
        assert!(!ui.left && !held.mouse_down);
        assert!(held.press(KeyCode::KeyJ, false, &mut ui));
        let fresh = held.filter(PadState { primary: true, mv: [1., -0.8], ..pad }, false);
        assert!(fresh.primary);
        assert_eq!(fresh.mv, [1., 0.]);
        assert_eq!(fresh.spin, 0.);
        assert_eq!(held.filter(PadState { spin: -1., ..pad }, false).spin, -1.);
        held.filter(PadState::default(), false);
        assert_eq!(held.filter(pad, false).mv, pad.mv);
        assert!(held.press(KeyCode::KeyA, false, &mut ui));
    }

    #[test]
    fn a_fixed_picture_is_drawn_as_large_as_fits_at_whole_px() {
        assert_eq!(fit((640, 360), (1920, 1080)), 3.0);
        assert_eq!(fit((640, 360), (1600, 900)), 2.0);
        // the narrower side decides
        assert_eq!(fit((640, 360), (1920, 800)), 2.0);
        assert_eq!(fit((640, 360), (640, 360)), 1.0);
        // a window smaller than the picture shows all of it, smaller
        assert_eq!(fit((640, 360), (320, 360)), 0.5);
        assert!(fit((640, 360), (0, 0)) > 0.0);
    }

    #[test]
    fn size_is_known_to_be_given_and_a_setup_asks_for_nothing_by_itself() {
        let args = |list: &str| parse(list.split_whitespace().map(str::to_string), "").unwrap();
        assert!(!args("--bench").size_given);
        let sized = args("--bench --size 400x225");
        assert!(sized.size_given && sized.size == (400, 225));
        let setup = Setup::new(Scene::new(Vec::new(), [100.0, 100.0], None, Default::default()));
        assert!(setup.lighting.is_none() && setup.size.is_none());
    }

    /// A game that implements only what it must gets the engine's camera, light and UI.
    #[test]
    fn the_hooks_are_off_unless_a_game_turns_them_on() {
        struct Plain;
        impl Play for Plain {
            fn update(&mut self, _: &mut Scene, _: &Assets, _: &Keys, _: f32, _: f32) {}
            fn auto(&mut self, _: &mut Scene, _: &Assets, _: f32, _: f32) {}
            fn done(&self) -> bool {
                true
            }
            fn report(&self, _: bool) -> bool {
                true
            }
            fn focus(&self) -> [f32; 2] {
                [0.0, 0.0]
            }
        }
        let plain = Plain;
        assert!(plain.camera().is_none() && plain.tilt().is_none() && !plain.has_pass());
        assert!(plain.hud_scale([1920.0, 1080.0], 3.0).is_none());
    }
}
