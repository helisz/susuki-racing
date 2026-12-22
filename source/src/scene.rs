//! Objects in a world, and the per-frame job of turning the ones in view into slice instances.
//!
//! `emit_object` is the skill's `drawStack` without the drawing: it walks the body and its moving parts slice by
//! slice and writes one `Instance` for each. The GPU does the rest.

use crate::assets::{Assets, ObjectDef, Sheet, Solid};
use crate::cinematic::Shot;
use crate::effects::{Burst, Effects, Emitter};
use crate::render::{flash_flags, Extras, Instance, Slab, SpriteInstance, DEPTH_RANGE, FLAG_SCALED, FLAG_SHADOW, SPRITE_ADDITIVE, SPRITE_BLOB, SPRITE_GLOW};
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

pub struct Camera {
    pub center: [f32; 2],
    pub angle: f32,
    /// Size of the low-res picture.
    pub view: [f32; 2],
    pub squash: f32,
    /// Whole px the finished picture is knocked aside this frame (`Scene::shake.offset` gives one); [0, 0] for a
    /// steady camera. The shaders add it after everything has snapped to pixels, so the ground, the objects and
    /// the sprites all move together and nothing else about the picture changes.
    pub shake: [f32; 2],
}

pub struct Options {
    /// Px each slice is raised above the one below.
    pub spacing: f32,
    /// Emit the top slice first. The picture is the same either way; the GPU can skip hidden pixels sooner.
    pub top_first: bool,
}

#[derive(Clone)]
pub enum Motion {
    /// Stays where it is put. `Scene` keeps the still objects in a grid to find the ones in view, so one that is
    /// moved by hand afterwards needs `Scene::regrid`, or `Motion::Free` from the start.
    Still,
    /// Moved by whoever owns it (a game writing `pos` every frame): the scene does not move it, and looks at it
    /// every frame instead of trusting a grid.
    Free,
    /// Straight line at a constant speed, wrapping at the world's edges.
    Travel { vel: [f32; 2] },
    /// Back and forth along y between two points, turning round at each end.
    Patrol { x: f32, y0: f32, y1: f32, speed: f32, offset: f32 },
    /// Round a circle, facing the way it goes. `speed` is in turns of the circle a second.
    Circle { centre: [f32; 2], radius: f32, speed: f32 },
    /// Back and forth between two points at `speed` px a second, facing the way it goes. `offset` 0..2 is where
    /// in the round trip it starts.
    Pace { a: [f32; 2], b: [f32; 2], speed: f32, offset: f32 },
}

/// The wind every swaying object bends in. It blows along `dir` and comes in gusts that roll across the world.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Wind {
    /// Direction in the world. Any length; it is made length 1 on the way to the GPU.
    pub dir: [f32; 2],
    /// How far a full gust leans a swaying top over, 0 (no wind) to 1 (as far sideways as the object is tall).
    pub strength: f32,
    /// Px from one gust to the next.
    pub gust_len: f32,
    /// Px a second the gusts travel.
    pub gust_speed: f32,
}

impl Default for Wind {
    fn default() -> Self {
        Wind { dir: [1.0, 0.35], strength: 0.4, gust_len: 260.0, gust_speed: 110.0 }
    }
}

/// A light standing in the world: a lantern, a fire. Within `radius` px of it the ground, objects and characters
/// are taken back toward the colours they were painted, tinted by `colour`: it shows by night, hardly by day.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Light {
    pub pos: [f32; 2],
    pub radius: f32,
    /// 0..1 each; more overexposes.
    pub colour: [f32; 3],
    /// How bright it is at its middle: 0..1 by night. This is multiplied by the sky's `dark` (0.35 at sunset), so a
    /// light that should show in full before night needs `1.0 / dark`.
    pub strength: f32,
}

/// What the time of day does to the picture: every pixel (but a lamp's) is multiplied by `mul` and has `add`
/// (0..255) added; `dark` 0..1 is how much the lights count.
#[derive(Clone, Copy)]
pub struct Sky {
    pub mul: [f32; 3],
    pub add: [f32; 3],
    pub dark: f32,
}

impl Sky {
    /// The meadow's dusk: the low sun warms what it lights and the dark goes toward violet.
    pub const DUSK: Sky = Sky { mul: [1.08, 0.95, 0.80], add: [8.0, 2.0, 12.0], dark: 0.35 };

    /// The sky at a time of day: 0 midnight, 0.25 sunrise, 0.5 noon, 0.75 sunset.
    pub fn at(day: f32) -> Sky {
        const NIGHT: Sky = Sky { mul: [0.34, 0.42, 0.66], add: [3.0, 5.0, 18.0], dark: 1.0 };
        const DAWN: Sky = Sky { mul: [0.92, 0.80, 0.82], add: [12.0, 5.0, 12.0], dark: 0.45 };
        const NOON: Sky = Sky { mul: [1.0, 1.0, 0.97], add: [0.0, 0.0, 0.0], dark: 0.0 };
        const KEYS: [(f32, Sky); 8] = [(0.0, NIGHT), (0.20, NIGHT), (0.27, DAWN), (0.38, NOON), (0.62, NOON), (0.75, Sky::DUSK), (0.86, NIGHT), (1.0, NIGHT)];
        let t = day.rem_euclid(1.0);
        let n = KEYS.iter().position(|k| k.0 > t).unwrap_or(KEYS.len() - 1).max(1);
        let (a, b) = (KEYS[n - 1], KEYS[n]);
        let f = ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
        let f = f * f * (3.0 - 2.0 * f);
        let mix = |x: [f32; 3], y: [f32; 3]| [0, 1, 2].map(|i| x[i] + (y[i] - x[i]) * f);
        Sky { mul: mix(a.1.mul, b.1.mul), add: mix(a.1.add, b.1.add), dark: a.1.dark + (b.1.dark - a.1.dark) * f }
    }
}

/// A direction on the screen (x right, y down) as one in the world, for a camera turned by `angle`. The squash of the
/// ground is left out: up on the screen is straight away from the camera.
pub fn screen_to_world(v: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [v[0] * c + v[1] * s, -v[0] * s + v[1] * c]
}

/// Something swaying objects lean away from, such as a character walking through grass. Where something tall
/// hides a pusher, it turns see-through there, so give the player one even on bare ground.
#[derive(Clone, Copy)]
pub struct Pusher {
    pub pos: [f32; 2],
    /// Px from `pos` at which the push fades to nothing.
    pub radius: f32,
    /// Lean at `pos` itself: 1 pushes a top right over.
    pub strength: f32,
}

#[derive(Clone)]
pub struct Object {
    pub def: usize,
    pub paint: usize,
    pub pos: [f32; 2],
    pub turn: f32,
    /// Px above the ground.
    pub alt: f32,
    /// Added to the object's animation clock, so identical objects do not move in step.
    pub phase: f32,
    pub motion: Motion,
    /// Bend in the wind, 0..1, instead of the amount its `ObjectDef` gives. `None` for nearly everything.
    pub sway: Option<f32>,
    /// Hit flash: 0 as painted, 1 all white (in 63 steps). Game code sets it and lets it fall back to 0.
    pub flash: f32,
    /// What cannot be walked through, instead of what its `ObjectDef` gives (`None` leaves it to the def).
    pub solid: Option<Solid>,
    /// Times its drawn size: 1 as painted. Anything else is drawn with every slice pixel that many screen px wide
    /// and the stack that many times as tall (slices are repeated to fill the gaps), and its solid part grows too.
    pub scale: f32,
    /// How fast its animation runs against the scene's clock: 1 as drawn, 0.5 at half speed, 0 frozen, negative
    /// backwards. Frames, moving parts, bob and blinking lamps all follow it (`anim_time`); wind does not. Changing
    /// it in the middle of a run makes the animation jump: `set_speed` changes it without one.
    pub speed: f32,
    /// How solid it is: 1 as painted, 0.5 half see-through, 0 not drawn. A see-through object is still lit and
    /// outlined, solid things in front hide it and solid things behind show through, evenly: it does not get denser
    /// where its own slices overlap. Of two see-through things over one pixel only the nearer is seen. Needs
    /// `Scene::emit_with`, which `app` uses; plain `emit` draws it solid.
    pub opacity: f32,
    /// Multiplies its colours, lamps too: [255, 255, 255] leaves them as painted. Needs `Scene::emit_with`.
    pub tint: [u8; 3],
    /// Tilt, in radians: `pitch` tips its top toward its front (the bottom edge of its slices), `roll` toward the
    /// right of its slices. It is rolled first, about the line from its back to its front, and then pitched, so a
    /// plane that climbs and banks banks about its own long axis. Both 0: upright, drawn as ever. A tilted object is
    /// drawn as a solid body (every slice a slab one slice thick), so it can go right round; what dips under the
    /// ground is cut off (`tilt_lift` gives the `alt` at which nothing does). It does not sway and is not seen
    /// through where it covers a pusher. Needs `Scene::emit_with`.
    pub pitch: f32,
    pub roll: f32,
    /// The point it tilts about, in slices above its base on the line through its pivot: 0 the middle of its base,
    /// so that it falls over like a tree; half its height (`ObjectDef::top`) to tumble about its middle.
    pub tilt_at: f32,
}

impl Default for Object {
    /// The first object of the assets, standing still at the world's corner as it was drawn. For filling in what a
    /// literal leaves out: `Object { def, pos, ..Object::default() }`.
    fn default() -> Object {
        Object { def: 0, paint: 0, pos: [0.0, 0.0], turn: 0.0, alt: 0.0, phase: 0.0, motion: Motion::Still, sway: None, flash: 0.0, solid: None, scale: 1.0, speed: 1.0, opacity: 1.0, tint: [255; 3], pitch: 0.0, roll: 0.0, tilt_at: 0.0 }
    }
}

/// World px a slice is thick: the camera of the art looks down at 48.6 degrees (`app::SQUASH` is its sine) and shows
/// a slice 1 px above the last, so a slice is 1 / cos 48.6 px of real height. That is what a stack measures along
/// the ground once it lies on its side.
pub const SLICE_THICK: f32 = 1.511_857_9;

/// Where a point of an object goes when the object is tilted: `p` is x, y in px from the point it tilts about (x
/// toward the right of its slices, y toward their bottom edge) and px above it. The same as `tilt_fwd` in slabs.wgsl.
pub fn tilted_point(p: [f32; 3], pitch: f32, roll: f32) -> [f32; 3] {
    let ((sp, cp), (sr, cr)) = (pitch.sin_cos(), roll.sin_cos());
    let a = [p[0] * cr + p[2] * sr, p[1], -p[0] * sr + p[2] * cr];
    [a[0], a[1] * cp + a[2] * sp, -a[1] * sp + a[2] * cp]
}

/// Px to add to `Object::alt` so that an object tilted like this rests on the ground instead of dipping into it:
/// how far the lowest corner of the box round it would be under the ground (0 if none is). For the camera of the art;
/// `tilt_at` and `scale` as in `Object`.
pub fn tilt_lift(def: &ObjectDef, pitch: f32, roll: f32, tilt_at: f32, scale: f32) -> f32 {
    let (hw, hh) = (def.w as f32 * 0.5 * scale, def.h as f32 * 0.5 * scale);
    let mut lowest = f32::MAX;
    for corner in 0..8 {
        // from the first slice, which lies on the ground, to the last: an upright object needs no lift
        let z = if corner & 4 == 0 { 0.0 } else { def.top as f32 - 1.0 };
        let p = [if corner & 1 == 0 { -hw } else { hw }, if corner & 2 == 0 { -hh } else { hh }, (z - tilt_at) * SLICE_THICK * scale];
        lowest = lowest.min(tilted_point(p, pitch, roll)[2] / SLICE_THICK + tilt_at * scale);
    }
    (-lowest).max(0.0)
}

impl Object {
    /// Seconds into its animation when the scene's clock reads `time`.
    pub fn anim_time(&self, time: f32) -> f32 {
        anim_time(time, self.phase, self.speed)
    }

    /// Changes `speed` at scene time `time` and moves `phase` so that the animation carries on from where it is.
    pub fn set_speed(&mut self, speed: f32, time: f32) {
        self.phase = self.anim_time(time) - time * speed;
        self.speed = speed;
    }
}

/// An object's animation clock: the scene's, run at the object's `speed`, plus its `phase`. At speed 1 this is the
/// plain sum it always was.
pub fn anim_time(time: f32, phase: f32, speed: f32) -> f32 {
    if speed == 1.0 { time + phase } else { time * speed + phase }
}

/// A flat sprite: a character (or anything else drawn as one upright picture) standing at a point on the ground.
/// A sheet that is `additive` or `glow` is drawn blended in the effects pass; any other is solid, lit, outlined
/// and has a blob shadow.
pub struct Sprite {
    /// Index into `Assets::sprites.sheets`.
    pub sheet: usize,
    /// Index into that sheet's `anims` (`SpriteSheet::anim(name)` finds it).
    pub anim: usize,
    pub pos: [f32; 2],
    /// Px above the ground.
    pub alt: f32,
    /// The way it faces, as for objects: 0 faces +y, `facing(dir)` gives the turn for a direction.
    pub turn: f32,
    /// Seconds into the animation. `Scene::update` advances it; set it to 0 when you change `anim`.
    pub time: f32,
    /// Hit flash, 0..1 toward white.
    pub flash: f32,
    pub scale: f32,
    /// Turn of the picture itself on screen, in radians: for effect sprites such as a slash arc.
    pub spin: f32,
    /// Multiplies the colour; the last byte is the opacity. For an effect sprite that is how strongly it is blended.
    /// A character with less than 255 is see-through as an object is (`Object::opacity`), if the frame is built with
    /// `Scene::emit_sprites_with`, which `app` uses.
    pub tint: [u8; 4],
    pub motion: Motion,
}

impl Sprite {
    pub fn new(sheet: usize, anim: usize, pos: [f32; 2], turn: f32) -> Sprite {
        Sprite { sheet, anim, pos, alt: 0.0, turn, time: 0.0, flash: 0.0, scale: 1.0, spin: 0.0, tint: [255; 4], motion: Motion::Still }
    }
}

/// Screen shake. `kick` it on a hit; it dies away by itself and `offset` is what the camera should use.
pub struct Shake {
    /// How far the picture is thrown about right now, in px.
    pub amount: f32,
    /// How fast that dies away: it falls to 1/e in `1 / decay` seconds.
    pub decay: f32,
    /// This frame's offset in whole px: put it in `Camera::shake`.
    pub offset: [f32; 2],
    /// The scene's clock at the last update.
    time: f32,
}

impl Shake {
    /// Shakes by up to `px` pixels. A smaller kick during a bigger shake changes nothing.
    pub fn kick(&mut self, px: f32) {
        if px > self.amount {
            // the offset too, at once: the frame that shows the hit is the one that should jump furthest
            self.amount = px;
            self.wobble();
        }
    }

    fn wobble(&mut self) {
        // two sines that never line up: jumps about without needing a random number
        self.offset = [round(self.amount * (self.time * 83.0).sin()), round(self.amount * (self.time * 97.0 + 1.3).sin())];
    }

    fn update(&mut self, time: f32, dt: f32) {
        self.amount *= (-self.decay * dt).exp();
        if self.amount < 0.5 {
            self.amount = 0.0;
        }
        self.time = time;
        self.wobble();
    }
}

/// City streets the ground shader draws: blocks of `block` px repeating every `pitch` px.
pub struct Streets {
    pub pitch: [f32; 2],
    pub block: [f32; 2],
}

/// The meadow the ground shader draws for the field scene (`meadow_at` in light.wgsl): a grass floor with bare
/// patches, a round yard of trodden earth and a path that runs south from it, swinging from side to side. The
/// functions here give the same shapes as the shader, so things can be planted to match the painted ground.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Meadow {
    /// Middle of the yard; the path leaves it southward (+y).
    pub yard: [f32; 2],
    pub yard_r: f32,
    /// Px the path swings either side of the yard's x, the px one whole swing takes, and half the path's width.
    pub swing: f32,
    pub swing_len: f32,
    pub half: f32,
    /// A stream that crosses the meadow from west to east; the path fords it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stream: Option<Stream>,
}

/// Running water, drawn by the ground shader (`meadow_at`). It runs along `y`, swinging `swing` px either side
/// over every `swing_len` px, and is `half` px wide either side of its middle.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Stream {
    pub y: f32,
    pub swing: f32,
    pub swing_len: f32,
    pub half: f32,
}

impl Stream {
    /// Px from the water's edge: negative in the water.
    pub fn off(&self, p: [f32; 2]) -> f32 {
        (p[1] - (self.y + self.swing * (p[0] * 2.0 * PI / self.swing_len).sin())).abs() - self.half
    }
}

/// Rain and fog, each 0 (none) to 1. The light pass draws them over the picture.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Weather {
    #[serde(default)]
    pub rain: f32,
    #[serde(default)]
    pub fog: f32,
}

/// How light and fog fade out: in a few steps, with their edges broken up by a pattern.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Dither {
    pub pattern: Pattern,
    /// Steps of brightness from a light's middle to its edge: 2 to 16. Fewer looks more like a small palette.
    pub steps: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pattern {
    /// Random specks, fixed to the screen. Lamp halos on the ground stay smooth.
    Noise,
    /// An ordered 4 x 4 pattern (Bayer's), fixed to the ground.
    Fine,
    /// The same with 2 x 2: bolder, plainly a checkerboard.
    Coarse,
}

impl Default for Dither {
    fn default() -> Self {
        Dither { pattern: Pattern::Noise, steps: 6.0 }
    }
}

/// A number 0..1 for a whole-number place: the same integer arithmetic as `hash2` in light.wgsl.
pub fn hash2(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise 0..1 that changes over about `cell` px: `vnoise` in light.wgsl.
pub fn vnoise(p: [f32; 2], cell: f32) -> f32 {
    let q = [p[0] / cell, p[1] / cell];
    let i = [q[0].floor(), q[1].floor()];
    let u = [0, 1].map(|k| {
        let f = q[k] - i[k];
        f * f * (3.0 - 2.0 * f)
    });
    let (x, y) = (i[0] as i32, i[1] as i32);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    mix(mix(hash2(x, y), hash2(x + 1, y), u[0]), mix(hash2(x, y + 1), hash2(x + 1, y + 1), u[0]), u[1])
}

impl Meadow {
    /// Where the middle of the path is at this y (south of the yard).
    pub fn path_x(&self, y: f32) -> f32 {
        let south = y - self.yard[1];
        self.yard[0] + self.swing * (south * 6.2832 / self.swing_len).sin() * ((south - 340.0) / 300.0).clamp(0.0, 1.0)
    }

    /// Px from the edge of the path or the yard: negative on them. (The painted edge is ragged by a few px.)
    pub fn off_path(&self, p: [f32; 2]) -> f32 {
        let yard = ((p[0] - self.yard[0]).powi(2) + (p[1] - self.yard[1]).powi(2)).sqrt() - self.yard_r;
        if p[1] > self.yard[1] { yard.min((p[0] - self.path_x(p[1])).abs() - self.half) } else { yard }
    }

    /// How bare the ground is at a place, 0..1: the shader paints earth instead of grass above 0.63.
    pub fn bare(p: [f32; 2]) -> f32 {
        let p = [p[0].floor(), p[1].floor()];
        vnoise(p, 190.0) * 0.65 + vnoise([p[0] + 311.0, p[1] + 97.0], 53.0) * 0.35
    }
}

pub struct Scene {
    pub objects: Vec<Object>,
    /// Opt in to sharing templates for the leading run of simple static
    /// scenery in `emit_with`. Place repeated single-frame objects first. The first
    /// incompatible ordinary object ends the run to preserve drawing order.
    /// Faded, tinted or tilted props still go into the slab buffers. Off by default.
    pub share_scenery: bool,
    pub world: [f32; 2],
    pub streets: Option<Streets>,
    /// The field scene's ground; `None` everywhere else.
    pub meadow: Option<Meadow>,
    /// A colour for the whole picture that is not the time of day's: when set it is used in its place.
    pub grade: Option<Sky>,
    pub time: f32,
    /// The time of day, 0..1 (0 midnight, 0.5 noon): it colours the whole picture and brings the lights up at
    /// night. `None`: no time of day (a meadow then gets its dusk, anything else is left as painted).
    pub day: Option<f32>,
    /// Seconds a whole day takes; 0 and the time of day stands still.
    pub day_secs: f32,
    /// Lights standing in the world. Only the `render::MAX_LIGHTS` nearest the camera shine.
    pub lights: Vec<Light>,
    pub weather: Weather,
    pub dither: Dither,
    /// The ground's tile layer: paths, floors and markings painted from a sheet of tiles over the ground the shader
    /// draws. `None` (the usual) costs nothing. See `tiles::TileMap`.
    pub tiles: Option<crate::tiles::TileMap>,
    /// Softer shadows on the ground: this many px either side of a shadow's edge are broken up with the dither
    /// pattern (`Scene::dither`), 0 to 3. 0, the usual, is a hard edge. Shadows darken the ground and whatever is
    /// painted on it either way: a marking under a shadow stays readable.
    pub shadow_edge: f32,
    pub wind: Wind,
    /// Filled by whoever moves the things that push: clear it and push the current ones each frame.
    /// Only the first `render::MAX_PUSHERS` (16) reach the GPU.
    pub pushers: Vec<Pusher>,
    /// The sway test only: the object that `update` makes the one pusher follow.
    pub pusher_object: Option<usize>,
    /// Flat sprites: characters and anything else drawn as one upright picture.
    pub sprites: Vec<Sprite>,
    /// Particles and the emitters that make them.
    pub effects: Effects,
    pub shake: Shake,
    /// Where a still camera should look: the middle of the world, or of the action in a test scene.
    pub focus: [f32; 2],
    /// The sprite test only: the script that keeps setting off effects.
    show: Option<Show>,
    /// Where the still objects are, for `emit`. Built by `update` and again whenever objects were added or taken away.
    grid: Option<ObjectGrid>,
    /// Kept between frames so `emit` allocates nothing: the objects that may be in view.
    near: std::cell::RefCell<Vec<u32>>,
}

/// The still objects by square of the world, and the others in a list. `emit` asks only the squares the picture
/// can show, so a frame costs what is in view and not what is in the world.
struct ObjectGrid {
    /// Objects the grid was built for: a different number means it is stale.
    count: usize,
    cols: usize,
    rows: usize,
    /// `items[start[c]..start[c + 1]]` are the objects standing in square `c`.
    start: Vec<u32>,
    items: Vec<u32>,
    /// Objects that are not `Motion::Still`.
    movers: Vec<u32>,
    /// The largest `Object::scale` and the highest `Object::alt` of any object.
    scale: f32,
    alt: f32,
}

/// Px along one side of a square of the grid.
const SQUARE: f32 = 96.0;

impl ObjectGrid {
    fn new(objects: &[Object], world: [f32; 2]) -> ObjectGrid {
        let cols = ((world[0] / SQUARE).ceil() as usize).clamp(1, 1024);
        let rows = ((world[1] / SQUARE).ceil() as usize).clamp(1, 1024);
        let mut grid = ObjectGrid { count: objects.len(), cols, rows, start: vec![0; cols * rows + 1], items: Vec::new(), movers: Vec::new(), scale: 1.0, alt: 0.0 };
        let still = |o: &Object| matches!(o.motion, Motion::Still);
        for (n, o) in objects.iter().enumerate() {
            grid.scale = grid.scale.max(o.scale);
            grid.alt = grid.alt.max(o.alt);
            if still(o) {
                let c = grid.square(o.pos);
                grid.start[c + 1] += 1;
            } else {
                grid.movers.push(n as u32);
            }
        }
        for c in 0..cols * rows {
            grid.start[c + 1] += grid.start[c];
        }
        let mut next = grid.start.clone();
        grid.items = vec![0; grid.start[cols * rows] as usize];
        for (n, o) in objects.iter().enumerate().filter(|(_, o)| still(o)) {
            let c = grid.square(o.pos);
            grid.items[next[c] as usize] = n as u32;
            next[c] += 1;
        }
        grid
    }

    /// The square a place is in; places outside the world count as in the square at its edge.
    fn column(&self, x: f32) -> usize {
        ((x / SQUARE).floor().max(0.0) as usize).min(self.cols - 1)
    }
    fn row(&self, y: f32) -> usize {
        ((y / SQUARE).floor().max(0.0) as usize).min(self.rows - 1)
    }
    fn square(&self, at: [f32; 2]) -> usize {
        self.row(at[1]) * self.cols + self.column(at[0])
    }
}

/// The sprite test's script: where its stage is and which sprites and objects it plays with.
struct Show {
    origin: [f32; 2],
    /// Rounds played so far; one every `ROUND` seconds.
    rounds: usize,
    attacker: usize,
    victim: usize,
    /// Sheet indices of slash, spark, dust, petal, blood, hit (any may be missing).
    kinds: [Option<usize>; 6],
    /// Objects that flash white with every hit.
    flashing: Vec<usize>,
    /// The attacker's slash and the victim's hurt animations, then what each stands in between hits.
    fight: [usize; 2],
    idle: [usize; 2],
}
const ROUND: f32 = 0.5;

pub struct Rng(pub u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 32) as u32
    }
    pub fn f(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
    pub fn below(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }
}

/// Turn that points an object's front (the bottom edge of its slices), or a sprite's face, along `dir`.
pub fn facing(dir: [f32; 2]) -> f32 {
    (-dir[0]).atan2(dir[1])
}

impl Scene {
    /// One object standing where the skill's viewer puts it, for comparing pictures.
    pub fn single(def: usize, pos: [f32; 2], turn: f32, time: f32) -> Scene {
        let objects = vec![Object { def, paint: 0, pos, turn, alt: 0.0, phase: 0.0, motion: Motion::Still, sway: Some(0.0), flash: 0.0, solid: None, scale: 1.0, ..Object::default() }];
        Scene { time, ..Scene::new(objects, [0.0, 0.0], None, Effects::default()) }
    }

    pub fn new(objects: Vec<Object>, world: [f32; 2], streets: Option<Streets>, effects: Effects) -> Scene {
        Scene {
            objects,
            share_scenery: false,
            world,
            streets,
            meadow: None,
            grade: None,
            time: 0.0,
            day: None,
            day_secs: 0.0,
            lights: Vec::new(),
            weather: Weather::default(),
            dither: Dither::default(),
            tiles: None,
            shadow_edge: 0.0,
            wind: Wind::default(),
            pushers: Vec::new(),
            pusher_object: None,
            sprites: Vec::new(),
            effects,
            shake: Shake { amount: 0.0, decay: 9.0, offset: [0.0, 0.0], time: 0.0 },
            focus: [world[0] * 0.5, world[1] * 0.5],
            show: None,
            grid: None,
            near: Default::default(),
        }
    }

    /// A stand-in for a field of grass until there is grass art: about `count` of the object called `id` (parked
    /// cars, say) on bare ground, every one swaying fully, and a walker (who does not sway) going round in a circle
    /// and pushing them aside.
    pub fn sway_test(assets: &Assets, id: &str, count: usize, seed: u64) -> Result<Scene, String> {
        let find = |id: &str| assets.def(id).ok_or_else(|| format!("the sway test needs an object called {id}"));
        let (car, walker) = (find(id)?, find("walker")?);
        let mut rng = Rng(seed.max(1));
        // in rows, all nose to tail and just clear of each other, so a lean is easy to see against the neighbours
        let step = [assets.defs[car].w as f32 + 8.0, assets.defs[car].h as f32 + 7.0];
        // 4:3, so a 960 x 540 picture (which shows 960 x 720 px of ground) sees a good share of it
        let rows = ((count as f32 * 0.75 * step[0] / step[1]).sqrt().round() as usize).max(1);
        let cols = count.div_ceil(rows).max(1);
        let world = [cols as f32 * step[0], rows as f32 * step[1]];
        let mut objects = Vec::new();
        for j in 0..rows {
            for i in 0..cols {
                objects.push(Object {
                    def: car,
                    paint: rng.below(assets.defs[car].paints.len()),
                    pos: [(i as f32 + 0.4 + rng.f() * 0.2) * step[0], (j as f32 + 0.4 + rng.f() * 0.2) * step[1]],
                    turn: rng.below(2) as f32 * PI,
                    alt: 0.0,
                    phase: 0.0,
                    motion: Motion::Still,
                    sway: Some(1.0),
                    flash: 0.0,
                    solid: None,
                    scale: 1.0,
                    ..Object::default()
                });
            }
        }
        let pusher_object = Some(objects.len());
        objects.push(Object {
            def: walker,
            paint: 0,
            pos: [0.0, 0.0],
            turn: 0.0,
            alt: 0.0,
            phase: 0.0,
            motion: Motion::Circle { centre: [world[0] * 0.5, world[1] * 0.5], radius: world[1].min(600.0) * 0.3, speed: 0.08 },
            sway: Some(0.0),
            flash: 0.0,
            solid: None,
            scale: 1.0,
            ..Object::default()
        });
        let mut scene = Scene { pusher_object, ..Scene::new(objects, world, None, Effects::new(&assets.sprites)) };
        scene.update(0.0);
        Ok(scene)
    }

    /// A city of about `count` objects: blocks of apartments, traffic on the east-west streets, parked cars and
    /// patrolling walkers on the north-south streets, gunships and a few breakwaters overhead.
    pub fn city(assets: &Assets, count: usize, seed: u64) -> Result<Scene, String> {
        let find = |id: &str| assets.def(id).ok_or_else(|| format!("the city needs an object called {id}"));
        let (apartment, car, walker, gunship, breakwater) = (find("apartment")?, find("car")?, find("walker")?, find("gunship")?, find("breakwater")?);
        let mut rng = Rng(seed.max(1));
        let (pitch, block) = ([272.0f32, 220.0], [192.0f32, 148.0]);
        const PER_BLOCK: f32 = 25.0;   // 12 apartments, 8 moving cars, 3 parked cars, 2 walkers
        let n = ((count as f32 / (PER_BLOCK * 1.0104)).sqrt().round() as usize).max(1);
        let world = [n as f32 * pitch[0], n as f32 * pitch[1]];
        let mut objects = Vec::new();
        let paints = |def: usize| assets.defs[def].paints.len();

        for by in 0..n {
            for bx in 0..n {
                let (ox, oy) = (bx as f32 * pitch[0], by as f32 * pitch[1]);
                for j in 0..3 {
                    for i in 0..4 {
                        objects.push(Object {
                            def: apartment,
                            paint: rng.below(paints(apartment)),
                            pos: [ox + 30.0 + i as f32 * 44.0, oy + 30.0 + j as f32 * 44.0],
                            turn: rng.below(4) as f32 * PI / 2.0,
                            alt: 0.0,
                            phase: 0.0,
                            motion: Motion::Still,
                            sway: None,
                            flash: 0.0,
                            solid: None,
                            scale: 1.0,
                            ..Object::default()
                        });
                    }
                }
                // traffic: the lane nearer the block runs east, the other one west
                for lane in 0..2 {
                    let dir = if lane == 0 { 1.0 } else { -1.0 };
                    for i in 0..4 {
                        objects.push(Object {
                            def: car,
                            paint: rng.below(paints(car)),
                            pos: [ox + 20.0 + i as f32 * 68.0 + rng.f() * 14.0, oy + block[1] + 20.0 + lane as f32 * 32.0],
                            turn: facing([dir, 0.0]),
                            alt: 0.0,
                            phase: 0.0,
                            motion: Motion::Travel { vel: [dir * 46.0, 0.0] },
                            sway: None,
                            flash: 0.0,
                            solid: None,
                            scale: 1.0,
                            ..Object::default()
                        });
                    }
                }
                for i in 0..3 {
                    objects.push(Object {
                        def: car,
                        paint: rng.below(paints(car)),
                        pos: [ox + block[0] + 16.0, oy + 30.0 + i as f32 * 48.0 + rng.f() * 4.0],
                        turn: rng.below(2) as f32 * PI,
                        alt: 0.0,
                        phase: 0.0,
                        motion: Motion::Still,
                        sway: None,
                        flash: 0.0,
                        solid: None,
                        scale: 1.0,
                        ..Object::default()
                    });
                }
                for i in 0..2 {
                    objects.push(Object {
                        def: walker,
                        paint: rng.below(paints(walker)),
                        pos: [0.0, 0.0],
                        turn: 0.0,
                        alt: 0.0,
                        phase: rng.f() * 8.0,
                        motion: Motion::Patrol { x: ox + block[0] + 54.0, y0: oy + 26.0, y1: oy + block[1] - 26.0, speed: 14.0, offset: i as f32 + rng.f() * 0.6 },
                        sway: None,
                        flash: 0.0,
                        solid: None,
                        scale: 1.0,
                        ..Object::default()
                    });
                }
            }
        }
        let fly = |rng: &mut Rng, def: usize, alt: f32, speed: f32, dirs: &[[f32; 2]]| {
            let d = dirs[rng.below(dirs.len())];
            let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
            Object {
                def,
                paint: rng.below(paints(def)),
                pos: [rng.f() * world[0], rng.f() * world[1]],
                turn: facing(d),
                alt,
                phase: rng.f() * 6.0,
                motion: Motion::Travel { vel: [d[0] / len * speed, d[1] / len * speed] },
                sway: None,
                flash: 0.0,
                solid: None,
                scale: 1.0,
                ..Object::default()
            }
        };
        let ground = objects.len();
        for _ in 0..(ground / 100).max(1) {
            let speed = 30.0 + rng.f() * 20.0;
            let o = fly(&mut rng, gunship, 84.0, speed, &[[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0], [1.0, 1.0], [-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0]]);
            objects.push(o);
        }
        for _ in 0..(ground / 2500).max(1) {
            let o = fly(&mut rng, breakwater, 170.0, 12.0, &[[1.0, 0.0], [-1.0, 0.0]]);
            objects.push(o);
        }
        let mut scene = Scene::new(objects, world, Some(Streets { pitch, block }), Effects::new(&assets.sprites));
        scene.update(0.0);
        Ok(scene)
    }

    /// The sky now: the time of day's if there is one, dusk over a meadow, otherwise none.
    pub fn sky(&self) -> Option<Sky> {
        if self.grade.is_some() {
            return self.grade;
        }
        match (self.day, &self.meadow) {
            (Some(day), _) => Some(Sky::at(day)),
            (None, Some(_)) => Some(Sky::DUSK),
            _ => None,
        }
    }

    /// Looks again at where the still objects stand. `update` does it by itself when objects were added or taken
    /// away; call it after moving one that is `Motion::Still`.
    pub fn regrid(&mut self) {
        self.grid = Some(ObjectGrid::new(&self.objects, self.world));
    }

    pub fn update(&mut self, dt: f32) {
        if self.grid.as_ref().is_none_or(|g| g.count != self.objects.len()) {
            self.regrid();
        }
        self.time += dt;
        if let (Some(day), true) = (self.day, self.day_secs > 0.0) {
            self.day = Some((day + dt / self.day_secs).rem_euclid(1.0));
        }
        let (world, time) = (self.world, self.time);
        for o in &mut self.objects {
            o.motion.step(&mut o.pos, &mut o.turn, world, time, dt);
        }
        for s in &mut self.sprites {
            s.time += dt;
            s.motion.step(&mut s.pos, &mut s.turn, world, time, dt);
        }
        self.play_show(dt);
        self.effects.update(dt);
        self.shake.update(time, dt);
        if let Some(o) = self.pusher_object.and_then(|i| self.objects.get(i)) {
            self.pushers.clear();
            self.pushers.push(Pusher { pos: o.pos, radius: 70.0, strength: 1.0 });
        }
    }

    /// How hard the wind blows at a place right now, 0 to 1 before its strength: the same gusts slices.wgsl bends
    /// the grass with.
    pub fn gust(&self, at: [f32; 2]) -> f32 {
        let w = &self.wind;
        let l = (w.dir[0] * w.dir[0] + w.dir[1] * w.dir[1]).sqrt().max(1e-6);
        let (dx, dy) = (w.dir[0] / l, w.dir[1] / l);
        let u = (at[0] * dx + at[1] * dy - self.time * w.gust_speed) / w.gust_len.max(1.0);
        let v = (at[1] * dx - at[0] * dy) / w.gust_len.max(1.0);
        let turn = std::f32::consts::TAU;
        (0.5 + 0.3 * (turn * (u + 0.12 * (3.7 * v).sin())).sin() + 0.2 * (turn * (2.3 * u + 0.6 * v) + 1.7).sin()).clamp(0.0, 1.0)
    }

    /// Writes the slices of every object in view into `out`. Returns how many objects were in view.
    /// Every object is drawn solid, untinted and upright: `emit_with` is the one that knows `Object::opacity`,
    /// `tint`, `pitch` and `roll`.
    pub fn emit(&self, assets: &Assets, cam: &Camera, opts: &Options, out: &mut Vec<Instance>) -> usize {
        self.emit_all(assets, cam, opts, out, None, None)
    }

    /// `emit`, with the slices of objects that are tinted, see-through or tilted written into `extras` instead, for
    /// `Renderer::set_extras`. With `share_scenery`, repeated stacks also go into `extras`.
    pub fn emit_with(&self, assets: &Assets, cam: &Camera, opts: &Options, out: &mut Vec<Instance>, extras: &mut Extras) -> usize {
        extras.batch.clear();
        extras.slabs.clear();
        extras.see_through.clear();
        self.emit_all(assets, cam, opts, out, Some(extras), None)
    }

    /// `emit_with` for a cutscene: the originals a `Shot` hides are left out, and its temporary actors are drawn
    /// after the rest. Nothing in the scene is moved, so the grid of still objects stays right. An actor can be
    /// tinted, see-through or tilted like any object; it is never part of the shared scenery.
    pub fn emit_directed(&self, assets: &Assets, cam: &Camera, opts: &Options, shot: Option<&Shot>, out: &mut Vec<Instance>, extras: &mut Extras) -> usize {
        extras.batch.clear();
        extras.slabs.clear();
        extras.see_through.clear();
        self.emit_all(assets, cam, opts, out, Some(extras), shot)
    }

    fn emit_all(&self, assets: &Assets, cam: &Camera, opts: &Options, out: &mut Vec<Instance>, mut extras: Option<&mut Extras>, shot: Option<&Shot>) -> usize {
        out.clear();
        let (cc, cs) = (cam.angle.cos(), cam.angle.sin());
        let mut seen = 0;
        // Which objects to look at: all of them, or with a grid those in the squares the picture can show. The
        // picture's corners on the ground give a box in the world; it is widened by as far as any object can reach
        // into the picture from outside it (its width, its lean, and its height, which stands up the screen).
        let mut near = self.near.borrow_mut();
        near.clear();
        match self.grid.as_ref().filter(|g| g.count == self.objects.len()) {
            _ if shot.is_some_and(|f| f.hide_world) => {}
            Some(grid) => {
                let reach = assets.defs.iter().map(|d| d.radius + 4.0 + 2.0 * d.top as f32 * opts.spacing.max(1.0)).fold(0.0, f32::max) * grid.scale + grid.alt;
                let (hw, hh) = (cam.view[0] * 0.5 + reach + 16.0, (cam.view[1] * 0.5 + reach + 16.0) / cam.squash.max(0.05));
                let (ex, ey) = (hw * cc.abs() + hh * cs.abs(), hw * cs.abs() + hh * cc.abs());
                let (c0, c1) = (grid.column(cam.center[0] - ex), grid.column(cam.center[0] + ex));
                let (r0, r1) = (grid.row(cam.center[1] - ey), grid.row(cam.center[1] + ey));
                for r in r0..=r1 {
                    let (a, b) = (grid.start[r * grid.cols + c0] as usize, grid.start[r * grid.cols + c1 + 1] as usize);
                    near.extend_from_slice(&grid.items[a..b]);
                }
                near.extend_from_slice(&grid.movers);
                // in the order the objects are stored, so the picture is the same with the grid as without
                near.sort_unstable();
            }
            None => near.extend(0..self.objects.len() as u32),
        }
        let mut sharing = self.share_scenery;
        // The scene's own objects, less the ones a shot hides, then the shot's actors. Only the originals come from
        // the grid: an actor may stand anywhere, and is culled where it is drawn.
        let originals = near.iter().map(|&n| n as usize).filter(|&n| shot.is_none_or(|f| !f.is_hidden(n))).map(|n| (Some(n), &self.objects[n], None));
        let actors = shot.map_or(&[][..], |f| &f.actors[..]).iter()
            .filter(|a| assets.defs.get(a.object.def).is_some_and(|d| a.object.paint < d.paints.len()))
            .map(|a| (None, &a.object, Some(a)));
        for (n, o, actor) in originals.chain(actors) {
            let def = &assets.defs[o.def];
            // An original runs on the scene's clock and so does a copy of one. An actor made for the shot runs on the
            // shot's. A held frame is the moment that frame starts, which holds the moving parts with it.
            let (t, shadow) = match actor {
                None => (o.anim_time(self.time), true),
                Some(a) => (match a.frame {
                    Some(i) => if def.fps > 0.0 { i.min(def.paints[o.paint].frames.len() - 1) as f32 / def.fps } else { 0.0 },
                    None => o.anim_time(if a.bound { self.time } else { shot.map_or(self.time, |f| f.time) }),
                }, a.shadow),
            };
            let rel = [o.pos[0] - cam.center[0], o.pos[1] - cam.center[1]];
            let sx = rel[0] * cc - rel[1] * cs + cam.view[0] * 0.5 + cam.shake[0];
            let sy = (rel[0] * cs + rel[1] * cc) * cam.squash + cam.view[1] * 0.5 + cam.shake[1];
            // a swaying object can lean as far sideways as it is tall
            let sway = o.sway.unwrap_or(def.sway);
            // and a tilted one can lie any way round: as far as it is tall, in world px, to every side
            let tilted = extras.is_some() && (o.pitch != 0.0 || o.roll != 0.0);
            let r = (def.radius + 4.0 + if tilted { def.top as f32 * SLICE_THICK } else if sway > 0.0 { def.top as f32 * opts.spacing } else { 0.0 }) * o.scale.max(1.0);
            let tall = def.top as f32 * opts.spacing * o.scale.max(1.0) + o.alt + 8.0;
            let low = 3.0 + o.alt * SHADOW_SLOPE;
            if sx + r + low < 0.0 || sx - r > cam.view[0] || sy + r + low < 0.0 || sy - r - tall > cam.view[1] {
                continue;
            }
            seen += 1;
            let slab = tilted || o.opacity < 1.0 || o.tint != [255; 3];
            if let Some(extra) = extras.as_deref_mut().filter(|_| sharing && !slab && actor.is_none()) {
                // Place these in one ordered draw before the regular instances.
                // Stop at the first incompatible solid to preserve depth ties.
                if matches!(o.motion, Motion::Still) && o.scale == 1.0 && o.alt == 0.0 && o.flash == 0.0
                    && o.sway.is_none() && o.solid.is_none() && def.parts.is_empty() && def.bob.is_none()
                    && def.paints[o.paint].frames.len() == 1 {
                    extra.batch.add((o.def, o.paint), o.pos, o.turn + cam.angle, t, &mut extra.scratch,
                        |v| emit_object(def, o, t, cam.angle, opts, true, v));
                    continue;
                }
                sharing = false;
                extra.batch.ended = n;
            }
            let Some(extras) = extras.as_deref_mut().filter(|_| slab) else {
                emit_object(def, o, t, cam.angle, opts, shadow, out);
                continue;
            };
            let opacity = (o.opacity.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            if opacity == 0 {
                continue;
            }
            let tint = [o.tint[0], o.tint[1], o.tint[2], opacity];
            let Extras { slabs, see_through, scratch, .. } = extras;
            let list = if opacity < 255 { see_through } else { slabs };
            if tilted {
                emit_tilted(def, o, t, cam, opts, tint, list);
            } else {
                // upright: the very slices `emit` would write, with a tint
                scratch.clear();
                emit_object(def, o, t, cam.angle, opts, shadow, scratch);
                list.extend(scratch.iter().map(|&slice| Slab { slice, tint, tilt: [0.0; 4], more: [0.0; 4] }));
            }
        }
        seen
    }
}

/// How far a flying object's shadow slides away, in px per px of altitude.
const SHADOW_SLOPE: f32 = 0.3;
/// How much of the top's sideways bend the ground shadow follows.
const SHADOW_SWAY: f32 = 0.25;

fn frame(sheets: &[Sheet], t: f32, fps: f32) -> &Sheet {
    // a clock that runs backwards (`Object::speed` below 0) goes through the frames backwards, round and round
    &sheets[((t * fps + 1e-4).floor() as i64).rem_euclid(sheets.len() as i64) as usize]
}

fn round(v: f32) -> f32 {
    (v + 0.5).floor()
}

struct Live<'a> {
    sheet: &'a Sheet,
    at: [f32; 2],
    rot: [f32; 2],
    z: i32,
    count: i32,
}

// Inlined into `emit`, as it was when that was its only caller: called, it costs a seventh more of the time to build the list.
#[inline(always)]
fn emit_object(def: &ObjectDef, o: &Object, t: f32, cam_angle: f32, opts: &Options, shadow: bool, out: &mut Vec<Instance>) {
    let paint = &def.paints[o.paint];
    let body = frame(&paint.frames, t, def.fps);
    let turn = (o.turn + cam_angle) as f64;
    let (c, s) = (turn.cos() as f32, turn.sin() as f32);
    let (hw, hh) = ((def.w / 2) as f32, (def.h / 2) as f32);
    let alt = round(o.alt);
    let raise = alt + if def.bob.is_some() { round(def.curve(&def.bob, t)) } else { 0.0 };
    let alt_slices = round(alt / opts.spacing.max(0.25)) as i32;
    // A scaled object: its turn carries the scale (see FLAG_SCALED), its lighting looks that much further round each
    // pixel, and it is emitted one layer for every px of height, each showing the slice that is at that height.
    let scale = if o.scale > 0.0 { o.scale } else { 1.0 };
    let scaled = scale != 1.0;
    let light_scale = if scaled { ((def.light_scale as f32 * scale).round() as i16).clamp(1, 3) } else { def.light_scale as i16 };
    let flags = (paint.blink_base as i16 & 63) | (light_scale << 6) | flash_flags(o.flash) | if scaled { FLAG_SCALED } else { 0 };
    let (c, s) = (c * scale, s * scale);
    // Bend: the px a slice moves sideways at a full lean. It grows with the square of the slice's height, so the
    // base stays planted and the top reaches as far as the object is tall. Zero for objects that do not sway.
    let sway = o.sway.unwrap_or(def.sway).clamp(0.0, 1.0);
    let span = ((def.top as f32 - 1.0) * opts.spacing * scale).max(1.0);
    // `up` is how far above the ground the slice is drawn, in px
    // What is drawn to bend a lot and can be walked through (grass, pampas) is also trodden down by pushers. The
    // shader is told by a negative bend, which is why even the lowest slice gets a little: it is darkened in the
    // hollow too.
    let trodden = sway > 0.0 && def.sway > 0.5 && o.solid.is_none() && def.solid.is_none();
    let bend = |up: f32| if trodden { -(sway * up * up / span).max(1e-3) } else if sway > 0.0 { sway * up * up / span } else { 0.0 };

    let mut live: [Option<Live>; 8] = Default::default();
    let mut top = def.count as i32;
    for (n, p) in def.parts.iter().enumerate().take(8) {
        let pt = turn + def.curve(&p.turn, t) as f64;
        let z = p.z + round(def.step(&p.lift, t)) as i32;
        top = top.max(z + p.count as i32);
        live[n] = Some(Live {
            sheet: frame(&paint.parts[n], t, p.fps),
            at: [p.at[0] + def.curve(&p.move_x, t) + 0.5 - hw, p.at[1] + def.curve(&p.move_y, t) + 0.5 - hh],
            rot: [pt.cos() as f32 / scale, pt.sin() as f32 / scale],
            z,
            count: p.count as i32,
        });
    }

    let (bc, bs) = (c / (scale * scale), s / (scale * scale));
    // Slices drawn more than a px apart (a scaled object, or a camera tilted low) would show gaps between them:
    // then a layer is drawn for every px of height, each showing the slice at that height.
    let stretched = scaled || opts.spacing > 1.0;
    let mut slice = |layer: i32| {
        // as drawn, a layer is a slice; stretched, a layer is one px of height
        let (z, up) = if stretched { ((layer as f32 / (opts.spacing * scale)) as i32, layer as f32) } else { (layer, layer as f32 * opts.spacing) };
        let lift = round(up) + raise;
        let depth = (lift + 1.0 + z as f32 / 256.0) / DEPTH_RANGE;
        let height = if stretched { (layer + 1) as i16 + alt as i16 } else { (z + 1 + alt_slices) as i16 };
        if z < def.count as i32 {
            let sl = body.slices[z as usize];
            if sl.w > 0 {
                out.push(Instance {
                    anchor: o.pos,
                    part: [0.0, 0.0],
                    rot: [c, s, bc, bs],
                    ltd: [lift, t, depth, bend(up)],
                    rect: [sl.x, sl.y, sl.w, sl.h],
                    misc: [sl.ox, sl.oy, height, flags],
                });
            }
        }
        for (n, q) in live.iter().enumerate() {
            let Some(q) = q else { break };
            let zi = z - q.z;
            if zi < 0 || zi >= q.count {
                continue;
            }
            let sl = q.sheet.slices[zi as usize];
            if sl.w > 0 {
                out.push(Instance {
                    anchor: o.pos,
                    part: q.at,
                    rot: [c, s, q.rot[0], q.rot[1]],
                    ltd: [lift, t, depth + (n + 1) as f32 / (2048.0 * DEPTH_RANGE), bend(up)],
                    rect: [sl.x, sl.y, sl.w, sl.h],
                    misc: [sl.ox, sl.oy, height, flags],
                });
            }
        }
    };
    let layers = if stretched { (top as f32 * opts.spacing * scale).ceil() as i32 } else { top };
    if opts.top_first {
        (0..layers).rev().for_each(&mut slice);
    } else {
        (0..layers).for_each(&mut slice);
    }

    if !shadow {
        return;
    }
    // ground shadow: the footprint slice, drawn flat and below everything
    let sl = body.slices[(def.shadow_slice as usize).min(body.slices.len() - 1)];
    if sl.w > 0 {
        out.push(Instance {
            anchor: o.pos,
            part: [0.0, 0.0],
            rot: [c, s, bc, bs],
            ltd: [round(3.0 * scale) + round(o.alt * SHADOW_SLOPE), t, 0.5 / DEPTH_RANGE, if sway > 0.0 { sway * span * SHADOW_SWAY } else { 0.0 }],
            rect: [sl.x, sl.y, sl.w, sl.h],
            misc: [sl.ox, sl.oy, 0, flags | FLAG_SHADOW],
        });
    }
}

/// The slabs of a tilted object and, for each, its shadow. One slab for every slice of the body and of the parts,
/// whatever the scale and the camera's tilt: a slab is as thick as it needs to be, so nothing has to be repeated.
fn emit_tilted(def: &ObjectDef, o: &Object, t: f32, cam: &Camera, opts: &Options, tint: [u8; 4], out: &mut Vec<Slab>) {
    let paint = &def.paints[o.paint];
    let body = frame(&paint.frames, t, def.fps);
    let turn = (o.turn + cam.angle) as f64;
    let scale = if o.scale > 0.0 { o.scale } else { 1.0 };
    let (c, s) = (turn.cos() as f32 * scale, turn.sin() as f32 * scale);
    let (hw, hh) = ((def.w / 2) as f32, (def.h / 2) as f32);
    let raise = round(o.alt) + if def.bob.is_some() { round(def.curve(&def.bob, t)) } else { 0.0 };
    // A px of height shows as `rise` px on screen, and a slice as `spacing` px, so that is how thick a slice is.
    let rise = (1.0 - cam.squash * cam.squash).max(0.0).sqrt();
    let thick = if rise > 1e-3 { opts.spacing / rise } else { SLICE_THICK } * scale;
    let about = o.tilt_at * thick;
    let light_scale = ((def.light_scale as f32 * scale).round() as i16).clamp(1, 3);
    let flags = (paint.blink_base as i16 & 63) | (light_scale << 6) | flash_flags(o.flash);
    // The height the lighting compares is one number for a whole slab, that of its middle: a tilted roof is then
    // lit evenly, and the slabs of a leaning wall are told apart as the slices of an upright one are.
    let level = o.pitch.cos() * o.roll.cos();
    let height = |z: i32| (round(raise + (about + (z as f32 * thick - about) * level) * rise) + 1.0).clamp(1.0, 32767.0) as i16;
    let shadow = round(3.0 * scale) + round(o.alt * SHADOW_SLOPE);
    // Upright, an object's shadow is one slice of it, its footprint. Lying down every slice casts one. In between
    // the slices that do spread out from the footprint, all of them from 30 degrees on, so the shadow grows out of
    // the upright one as the object goes over and never jumps.
    let lean = (1.0 - level * level).max(0.0).sqrt();
    let casting = def.top as f32 * (lean * 2.0).min(1.0) + 0.5;
    let casts = |z: i32| (z as f32 - def.shadow_slice.min(def.count.saturating_sub(1)) as f32).abs() <= casting;

    let mut top = def.count as i32;
    let mut live: [Option<Live>; 8] = Default::default();
    for (n, p) in def.parts.iter().enumerate().take(8) {
        let pt = def.curve(&p.turn, t);
        let z = p.z + round(def.step(&p.lift, t)) as i32;
        top = top.max(z + p.count as i32);
        live[n] = Some(Live {
            sheet: frame(&paint.parts[n], t, p.fps),
            at: [p.at[0] + def.curve(&p.move_x, t) + 0.5 - hw, p.at[1] + def.curve(&p.move_y, t) + 0.5 - hh],
            rot: [pt.cos(), pt.sin()],
            z,
            count: p.count as i32,
        });
    }
    let mut slab = |sl: &crate::assets::Slice, z: i32, at: [f32; 2], rot: [f32; 2], bias: f32| {
        if sl.w == 0 {
            return;
        }
        let slice = Instance { anchor: o.pos, part: at, rot: [c, s, 0.0, 0.0], ltd: [shadow, t, bias, 0.0], rect: [sl.x, sl.y, sl.w, sl.h], misc: [sl.ox, sl.oy, height(z), flags] };
        let (tilt, more) = ([o.pitch, o.roll, about, z as f32], [rot[0], rot[1], thick, raise]);
        out.push(Slab { slice, tint, tilt, more });
        if casts(z) {
            out.push(Slab { slice: Instance { misc: [sl.ox, sl.oy, 0, flags | FLAG_SHADOW], ..slice }, tint, tilt, more });
        }
    };
    let mut layer = |z: i32| {
        if z < def.count as i32 {
            slab(&body.slices[z as usize], z, [0.0, 0.0], [1.0, 0.0], 0.0);
        }
        for (n, q) in live.iter().enumerate() {
            let Some(q) = q else { break };
            let zi = z - q.z;
            if zi >= 0 && zi < q.count {
                // a part wins over the body where both fill the same place, as it does upright
                slab(&q.sheet.slices[zi as usize], z, q.at, q.rot, (n + 1) as f32 / (2048.0 * DEPTH_RANGE));
            }
        }
    };
    if opts.top_first {
        (0..top).rev().for_each(&mut layer);
    } else {
        (0..top).for_each(&mut layer);
    }
}

impl Motion {
    /// Moves a thing on by `dt`. `time` is the scene's clock, which the motions that follow a fixed path read.
    fn step(&self, pos: &mut [f32; 2], turn: &mut f32, world: [f32; 2], time: f32, dt: f32) {
        match *self {
            Motion::Still | Motion::Free => {}
            Motion::Travel { vel } => {
                pos[0] = (pos[0] + vel[0] * dt).rem_euclid(world[0]);
                pos[1] = (pos[1] + vel[1] * dt).rem_euclid(world[1]);
            }
            Motion::Patrol { x, y0, y1, speed, offset } => {
                // u runs 0..2: down the street for the first half, back up for the second, with a turn at each end
                const E: f32 = 0.06;
                let u = (time * speed / (y1 - y0) + offset).rem_euclid(2.0);
                let v = (u + E).rem_euclid(2.0);
                let along = if u < 1.0 { u } else { 2.0 - u };
                *pos = [x, y0 + (y1 - y0) * along];
                *turn = if v < 2.0 * E {
                    PI + PI * v / (2.0 * E)
                } else if v < 1.0 {
                    0.0
                } else if v < 1.0 + 2.0 * E {
                    PI * (v - 1.0) / (2.0 * E)
                } else {
                    PI
                };
            }
            Motion::Circle { centre, radius, speed } => {
                let a = time * speed * 2.0 * PI;
                *pos = [centre[0] + a.cos() * radius, centre[1] + a.sin() * radius];
                *turn = facing([-a.sin(), a.cos()]);
            }
            Motion::Pace { a, b, speed, offset } => {
                let d = [b[0] - a[0], b[1] - a[1]];
                let len = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
                let u = (time * speed / len + offset).rem_euclid(2.0);
                let along = if u < 1.0 { u } else { 2.0 - u };
                *pos = [a[0] + d[0] * along, a[1] + d[1] * along];
                *turn = if u < 1.0 { facing(d) } else { facing([-d[0], -d[1]]) };
            }
        }
    }
}

/// Px added to an effect's depth, so a spark at a character's chest is not cut in half by that character.
const EFFECT_BIAS: f32 = 6.0;

impl Scene {
    /// The city with flat sprites in it, to prove them off-screen. Characters run through the gaps between the
    /// middle block's apartments and, both diagonals, across the block south of it, which is cleared of apartments
    /// to be a stage (a street is otherwise hidden behind the buildings south of it). On the stage: a row of eight
    /// standing still, one turned each way, a line of one burst of each effect every half second, falling petals,
    /// and two fighting; every second the fight lands a hit: flashes, sparks, blood and a shake. One more stands
    /// between two parked cars and one in front of an apartment.
    pub fn sprite_test(assets: &Assets, count: usize, seed: u64) -> Result<Scene, String> {
        let set = &assets.sprites;
        let sheet = |id: &str| set.sheet(id).ok_or_else(|| format!("the sprite test needs a sprite sheet called {id}"));
        let anim = |sheet: usize, name: &str| {
            set.sheets[sheet].anim(name).ok_or_else(|| format!("the sprite test needs sprite sheet {} to have an anim called {name}", set.sheets[sheet].id))
        };
        let people = [sheet("swordsman")?, sheet("bandit")?];
        let (mut idle, mut run) = ([0; 2], [0; 2]);
        for n in 0..2 {
            (idle[n], run[n]) = (anim(people[n], "idle")?, anim(people[n], "run")?);
        }
        let fight = [anim(people[0], "slash")?, anim(people[1], "hurt")?];
        let mut scene = Scene::city(assets, count, seed)?;
        let (pitch, block) = scene.streets.as_ref().map(|s| (s.pitch, s.block)).unwrap();
        let n = (scene.world[0] / pitch[0]).round() as usize;
        let o = [(n / 2) as f32 * pitch[0], (n / 2) as f32 * pitch[1]];
        let at = |x: f32, y: f32| [o[0] + x, o[1] + y];

        // clear the stage: no traffic on the street below the block, nobody walking the street beside it, and no
        // apartments on the block south of it
        let (car, walker, apartment) = (assets.def("car"), assets.def("walker"), assets.def("apartment"));
        scene.objects.retain(|ob| {
            let south = ob.pos[1] > o[1] + block[1] && ob.pos[1] < o[1] + pitch[1];
            let traffic = Some(ob.def) == car && matches!(ob.motion, Motion::Travel { .. }) && south;
            let beside = Some(ob.def) == walker && matches!(ob.motion, Motion::Patrol { x, y0, .. } if x > o[0] && x < o[0] + pitch[0] && y0 > o[1] && y0 < o[1] + pitch[1]);
            let stage = Some(ob.def) == apartment && ob.pos[0] > o[0] && ob.pos[0] < o[0] + block[0] && ob.pos[1] > o[1] + pitch[1] && ob.pos[1] < o[1] + pitch[1] + block[1];
            !(traffic || beside || stage)
        });
        let nearest = |objects: &[Object], def: Option<usize>, p: [f32; 2]| {
            let far = |ob: &Object| (ob.pos[0] - p[0]).powi(2) + (ob.pos[1] - p[1]).powi(2);
            (0..objects.len()).filter(|&i| Some(objects[i].def) == def && matches!(objects[i].motion, Motion::Still)).min_by(|&a, &b| far(&objects[a]).total_cmp(&far(&objects[b])))
        };
        let flashing = [nearest(&scene.objects, car, at(block[0] + 16.0, 126.0)), nearest(&scene.objects, apartment, at(162.0, 118.0))].into_iter().flatten().collect();

        let mut sprites = Vec::new();
        // runners: two on every path, half a round trip apart, so both ways along it are always on show
        let paths = [
            (at(52.0, -20.0), at(52.0, block[1] + 20.0)),      // through a gap between the apartments: down and up
            (at(140.0, -20.0), at(140.0, block[1] + 20.0)),
            (at(-20.0, 52.0), at(block[0] + 20.0, 52.0)),      // through a gap across the block: right and left
            (at(10.0, 236.0), at(140.0, 366.0)),               // across the stage: both diagonals
            (at(180.0, 236.0), at(50.0, 366.0)),
        ];
        for (n, &(a, b)) in paths.iter().enumerate() {
            for half in 0..2 {
                let who = (n + half) % 2;
                sprites.push(Sprite { motion: Motion::Pace { a, b, speed: 30.0, offset: half as f32 + n as f32 * 0.13 }, ..Sprite::new(people[who], run[who], a, 0.0) });
            }
        }
        // eight standing in a row, turned 0, 45, 90 ... degrees: the row shows every direction of the sheet
        for k in 0..8 {
            let who = k % 2;
            sprites.push(Sprite { time: k as f32 * 0.1, ..Sprite::new(people[who], idle[who], at(18.0 + k as f32 * 22.0, 252.0), k as f32 * PI / 4.0) });
        }
        // one between two parked cars (behind the near one), one in front of an apartment
        sprites.push(Sprite::new(people[0], idle[0], at(block[0] + 16.0, 54.0), 0.0));
        sprites.push(Sprite::new(people[1], idle[1], at(30.0, 142.0), 0.0));
        let attacker = sprites.len();
        sprites.push(Sprite::new(people[0], idle[0], at(120.0, 340.0), facing([1.0, 0.0])));
        sprites.push(Sprite::new(people[1], idle[1], at(140.0, 340.0), facing([-1.0, 0.0])));
        scene.sprites = sprites;

        let kinds = ["slash", "spark", "dust", "petal", "blood", "hit"].map(|id| set.sheet(id));
        if let Some(petal) = kinds[3] {
            let shape = Burst { up: [0.0, 6.0], scatter: 14.0, ..scene.effects.preset(petal) };
            scene.effects.emitters.push(Emitter { kind: petal, pos: at(40.0, 330.0), height: 46.0, rate: 10.0, left: f32::INFINITY, shape, owed: 0.0 });
        }
        scene.focus = at(120.0, 200.0);
        scene.show = Some(Show { origin: o, rounds: 0, attacker, victim: attacker + 1, kinds, flashing, fight, idle });
        Ok(scene)
    }

    /// Runs the sprite test's script; does nothing in any other scene.
    fn play_show(&mut self, dt: f32) {
        let Some(mut show) = self.show.take() else { return };
        let fade = |flash: &mut f32| *flash = (*flash - dt * 4.0).max(0.0);
        show.flashing.iter().for_each(|&i| fade(&mut self.objects[i].flash));
        fade(&mut self.sprites[show.victim].flash);
        let origin = show.origin;
        let at = |x: f32, y: f32| [origin[0] + x, origin[1] + y];
        while self.time >= (show.rounds + 1) as f32 * ROUND {
            show.rounds += 1;
            let fx = &mut self.effects;
            // one of each along the street, then sparks against a wall and sparks behind a parked car
            let lined_up = [(14.0, 1), (10.0, 14), (0.0, 8), (18.0, 8), (14.0, 10), (14.0, 1)];
            for (k, (height, count)) in lined_up.into_iter().enumerate() {
                let Some(kind) = show.kinds[k] else { continue };
                let shape = Burst { angle: if k == 0 { show.rounds as f32 * 0.8 } else { 0.0 }, ..fx.preset(kind) };
                fx.burst_with(kind, at(24.0 + k as f32 * 28.0, 296.0), height, count, &shape);
            }
            if let Some(spark) = show.kinds[1] {
                fx.burst(spark, at(118.0, 139.0), 12.0, 10);
                fx.burst(spark, at(208.0, 54.0), 6.0, 8);
            }
            let people = &mut self.sprites;
            if show.rounds % 2 == 0 {
                // the hit: the attacker swings, the victim flashes white and bleeds, the picture shakes
                let hit_at = people[show.victim].pos;
                for (who, name) in [(show.attacker, 0usize), (show.victim, 1)] {
                    people[who].anim = show.fight[name];
                    people[who].time = 0.0;
                }
                people[show.victim].flash = 1.0;
                for &i in &show.flashing {
                    self.objects[i].flash = 1.0;
                }
                if let Some(slash) = show.kinds[0] {
                    fx.burst(slash, [hit_at[0] - 8.0, hit_at[1]], 16.0, 1);
                }
                if let Some(spark) = show.kinds[1] {
                    let shape = Burst { dir: [1.0, 0.0], cone: 0.7, ..fx.preset(spark) };
                    fx.burst_with(spark, hit_at, 16.0, 12, &shape);
                }
                if let Some(blood) = show.kinds[4] {
                    fx.burst(blood, hit_at, 16.0, 8);
                }
                if let Some(hit) = show.kinds[5] {
                    fx.burst(hit, hit_at, 16.0, 1);
                }
                self.shake.kick(4.0);
            } else {
                for who in [show.attacker, show.victim] {
                    people[who].anim = show.idle[who - show.attacker];
                    people[who].time = 0.0;
                }
            }
        }
        self.show = Some(show);
    }

    /// Writes every flat sprite and particle in view: solid sprites and their blob shadows into `solid`, blended
    /// ones into `effects`. Returns how many sprites and how many particles were in view.
    /// A solid sprite's opacity (the last byte of `Sprite::tint`) is not used: `emit_sprites_with` is the one that does.
    pub fn emit_sprites(&self, assets: &Assets, cam: &Camera, solid: &mut Vec<SpriteInstance>, effects: &mut Vec<SpriteInstance>) -> (usize, usize) {
        self.emit_all_sprites(assets, cam, solid, effects, None)
    }

    /// `emit_sprites`, with the characters whose `Sprite::tint` has an opacity under 255 written into `extras`
    /// instead, with their blob shadows, for `Renderer::set_extras`: they are then see-through as objects are
    /// (`Object::opacity`). One with opacity 0 is not drawn.
    pub fn emit_sprites_with(&self, assets: &Assets, cam: &Camera, solid: &mut Vec<SpriteInstance>, effects: &mut Vec<SpriteInstance>, extras: &mut Extras) -> (usize, usize) {
        extras.sprites.clear();
        self.emit_all_sprites(assets, cam, solid, effects, Some(extras))
    }

    fn emit_all_sprites(
        &self, assets: &Assets, cam: &Camera, solid: &mut Vec<SpriteInstance>, effects: &mut Vec<SpriteInstance>, mut extras: Option<&mut Extras>,
    ) -> (usize, usize) {
        solid.clear();
        effects.clear();
        let sheets = &assets.sprites.sheets;
        let (cc, cs) = (cam.angle.cos(), cam.angle.sin());
        // is a picture reaching `reach` px from a point `height` px over `pos` in the picture at all?
        let in_view = |pos: [f32; 2], height: f32, reach: f32| {
            let rel = [pos[0] - cam.center[0], pos[1] - cam.center[1]];
            let sx = rel[0] * cc - rel[1] * cs + cam.view[0] * 0.5 + cam.shake[0];
            let sy = (rel[0] * cs + rel[1] * cc) * cam.squash + cam.view[1] * 0.5 + cam.shake[1] - height;
            sx + reach >= 0.0 && sx - reach <= cam.view[0] && sy + reach + height >= 0.0 && sy - reach <= cam.view[1]
        };
        let mut seen = (0, 0);
        for s in &self.sprites {
            let Some(sheet) = sheets.get(s.sheet) else { continue };
            let reach = (sheet.frame[0] + sheet.frame[1]) as f32 * s.scale.abs() + 4.0;
            if s.anim >= sheet.anims.len() || !in_view(s.pos, s.alt, reach) {
                continue;
            }
            seen.0 += 1;
            let effect = sheet.is_effect();
            let alt = round(s.alt.max(0.0));
            let cell = SpriteInstance {
                anchor: s.pos,
                lss: [alt, s.scale, s.spin, if effect { EFFECT_BIAS } else { 0.0 }],
                rect: sheet.cell(s.anim, sheet.dir(s.anim, s.turn + cam.angle), sheet.frame_at(s.anim, s.time)),
                misc: [sheet.pivot[0] as i16, sheet.pivot[1] as i16, (sheet.height + alt + 1.0) as i16, sheet.additive as i16 * SPRITE_ADDITIVE | sheet.glow as i16 * SPRITE_GLOW],
                tint: s.tint,
                extra: [(s.flash.clamp(0.0, 1.0) * 255.0 + 0.5) as u8, 0, 0, 0],
            };
            if effect {
                effects.push(cell);
                continue;
            }
            // a see-through character and its shadow go where the see-through objects go
            let (solid, opacity) = match extras.as_deref_mut().filter(|_| s.tint[3] < 255) {
                Some(_) if s.tint[3] == 0 => continue,
                Some(extras) => (&mut extras.sprites, s.tint[3]),
                None => (&mut *solid, 255),
            };
            solid.push(SpriteInstance { tint: [s.tint[0], s.tint[1], s.tint[2], opacity], ..cell });
            if sheet.shadow > 0.0 {
                // the blob shrinks a little and slides away as the sprite leaves the ground, like an object's shadow
                let rx = (sheet.shadow * s.scale * (1.0 - alt / 200.0).max(0.5)).max(1.0);
                solid.push(SpriteInstance {
                    anchor: s.pos,
                    // slid toward the lower right as far as the shadows of the things about it, so it shows beside the feet
                    lss: [4.0 + round(alt * SHADOW_SLOPE), 1.0, 0.0, 0.0],
                    rect: [0; 4],
                    misc: [round(rx) as i16, round(rx * cam.squash * 0.8).max(1.0) as i16, 0, SPRITE_BLOB],
                    tint: [0, 0, 0, opacity],
                    extra: [0; 4],
                });
            }
        }
        for p in &self.effects.particles {
            let Some(sheet) = sheets.get(p.kind) else { continue };
            let scale = p.scale();
            if !in_view(p.pos, p.height, (sheet.frame[0] + sheet.frame[1]) as f32 * scale + 4.0) {
                continue;
            }
            seen.1 += 1;
            // the sheet's first animation: round and round if it loops, otherwise once over the particle's life
            let a = &sheet.anims[0];
            let frame = if a.looped { sheet.frame_at(0, p.age) } else { ((p.age / p.life * a.frames as f32) as u32).min(a.frames - 1) };
            effects.push(SpriteInstance {
                anchor: p.pos,
                lss: [round(p.height), scale, p.angle, EFFECT_BIAS],
                rect: sheet.cell(0, 0, frame),
                misc: [sheet.pivot[0] as i16, sheet.pivot[1] as i16, 0, sheet.additive as i16 * SPRITE_ADDITIVE | sheet.glow as i16 * SPRITE_GLOW],
                tint: [p.tint[0], p.tint[1], p.tint[2], (p.tint[3] as f32 * p.alpha() + 0.5) as u8],
                extra: [(p.flash.clamp(0.0, 1.0) * 255.0 + 0.5) as u8, 0, 0, 0],
            });
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheets(n: usize) -> Vec<Sheet> {
        (0..n).map(|i| Sheet { slices: vec![crate::assets::Slice { x: i as u16, y: 0, w: 1, h: 1, ox: 0, oy: 0 }] }).collect()
    }

    #[test]
    fn speed_one_is_the_old_clock() {
        // the very same sum, bit for bit: pictures of objects that do not use `speed` must not change
        for (time, phase) in [(0.0f32, 0.0f32), (1.0 / 3.0, 0.17), (1234.567, 7.9), (0.1, -3.3)] {
            assert_eq!(anim_time(time, phase, 1.0).to_bits(), (time + phase).to_bits());
        }
    }

    #[test]
    fn speed_scales_freezes_and_reverses_the_clock() {
        assert_eq!(anim_time(10.0, 2.0, 0.5), 7.0);
        assert_eq!(anim_time(10.0, 2.0, 0.0), 2.0);
        assert_eq!(anim_time(99.0, 2.0, 0.0), 2.0);
        assert_eq!(anim_time(10.0, 2.0, -1.0), -8.0);
        let o = Object { phase: 1.5, speed: 2.0, ..Object::default() };
        assert_eq!(o.anim_time(4.0), 9.5);
    }

    #[test]
    fn set_speed_does_not_jump() {
        let mut o = Object { phase: 0.4, ..Object::default() };
        let before = o.anim_time(12.0);
        o.set_speed(0.0, 12.0);
        assert!((o.anim_time(12.0) - before).abs() < 1e-4);
        assert!((o.anim_time(50.0) - before).abs() < 1e-4, "frozen: later is the same moment");
        o.set_speed(-2.0, 50.0);
        assert!((o.anim_time(50.0) - before).abs() < 1e-3);
        assert!((o.anim_time(51.0) - (before - 2.0)).abs() < 1e-3, "and from there backwards at twice the speed");
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    #[test]
    fn roll_tips_the_top_to_the_right_and_pitch_to_the_front() {
        let quarter = PI / 2.0;
        let top = [0.0, 0.0, 10.0];
        assert!(close(tilted_point(top, 0.0, 0.0), top));
        assert!(close(tilted_point(top, 0.0, quarter), [10.0, 0.0, 0.0]), "rolled a quarter, the top lies to the right");
        assert!(close(tilted_point(top, quarter, 0.0), [0.0, 10.0, 0.0]), "pitched a quarter, the top lies to the front");
        assert!(close(tilted_point(top, 0.0, PI), [0.0, 0.0, -10.0]), "half a roll: upside down");
        // the right side goes down in a roll and stays where it is in a pitch
        assert!(close(tilted_point([4.0, 0.0, 0.0], 0.0, quarter), [0.0, 0.0, -4.0]));
        assert!(close(tilted_point([4.0, 0.0, 0.0], quarter, 0.0), [4.0, 0.0, 0.0]));
        // rolled first, then pitched: a plane nose-up by a quarter that banks turns about its own long axis, which
        // now points up, so its right wing swings round on the ground and does not dip
        let wing = tilted_point([5.0, 0.0, 0.0], quarter, 0.3);
        assert!((wing[0] - 5.0 * 0.3f32.cos()).abs() < 1e-4 && (wing[1] + 5.0 * 0.3f32.sin()).abs() < 1e-4 && wing[2].abs() < 1e-4, "{wing:?}");
        // a tilt moves nothing nearer to or further from the point it is about
        let p = tilted_point([3.0, -2.0, 7.0], 0.7, -1.9);
        assert!((p.iter().map(|v| v * v).sum::<f32>() - 62.0).abs() < 1e-3);
    }

    fn box_def(w: u32, h: u32, top: u32) -> ObjectDef {
        ObjectDef {
            id: String::new(), of: String::new(), size: 1.0, pack: 0, w, h, count: top, view: 1, pos: [0.0; 2], shadow_slice: 0, light_scale: 1, loop_secs: 1.0, fps: 1.0, rate: 1.0,
            bob: None, sway: 0.0, solid: None, parts: Vec::new(), paints: Vec::new(), radius: 1.0, top,
        }
    }

    #[test]
    fn tilt_lift_rests_a_tilted_object_on_the_ground() {
        let def = box_def(20, 10, 31);
        assert_eq!(tilt_lift(&def, 0.0, 0.0, 0.0, 1.0), 0.0, "upright it stands on the ground already");
        // on its side it lies on half its width, on its face on half its depth: world px, shown as that over the slice's thickness
        assert!((tilt_lift(&def, 0.0, PI / 2.0, 0.0, 1.0) - 10.0 / SLICE_THICK).abs() < 1e-3);
        assert!((tilt_lift(&def, PI / 2.0, 0.0, 0.0, 1.0) - 5.0 / SLICE_THICK).abs() < 1e-3);
        // upside down it stands on its top slice, 30 slices above the base
        assert!((tilt_lift(&def, 0.0, PI, 0.0, 1.0) - 30.0).abs() < 1e-3);
        // about its middle the same turn needs half of that, and a scaled object twice as much
        assert!((tilt_lift(&def, 0.0, PI, 15.0, 1.0) - 0.0).abs() < 1e-3);
        assert!((tilt_lift(&def, 0.0, PI / 2.0, 0.0, 2.0) - 20.0 / SLICE_THICK).abs() < 1e-3);
    }

    fn assets() -> Assets {
        crate::assets::load(std::path::Path::new("assets"), None).expect("the repository's assets")
    }

    fn camera() -> (Camera, Options) {
        (Camera { center: [100.0, 100.0], angle: 0.3, view: [400.0, 300.0], squash: 0.75, shake: [0.0, 0.0] }, Options { spacing: 1.0, top_first: true })
    }

    #[test]
    fn shared_scenery_preserves_order_and_all_slice_inputs_across_frames() {
        let assets = assets();
        let (mut cam, mut opts) = camera();
        let mut objects = Vec::new();
        for n in 0..48 {
            let def = assets.def(if n % 2 == 0 { "grass" } else { "pine" }).unwrap();
            objects.push(Object {
                def, paint: n % 3, pos: [80.0 + n as f32, 90.0], turn: n as f32 * 0.4,
                phase: n as f32 * 0.1, ..Object::default()
            });
        }
        // A moving object and the tree behind it must stay in the ordinary draw.
        objects.push(Object { def: assets.def("walker").unwrap(), motion: Motion::Free, pos: [100.0; 2], ..Object::default() });
        objects.push(Object { def: assets.def("pine").unwrap(), pos: [100.0; 2], ..Object::default() });
        let mut scene = Scene::new(objects, [200.0; 2], None, Effects::default());
        scene.regrid();
        let (mut plain, mut tail, mut extras) = (Vec::new(), Vec::new(), Extras::default());
        for (angle, spacing, top_first) in [(0.3, 0.8, true), (-1.0, 1.6, false)] {
            cam.angle = angle;
            opts.spacing = spacing;
            opts.top_first = top_first;
            scene.time += 0.25;
            scene.share_scenery = true;
            assert_eq!(scene.emit(&assets, &cam, &opts, &mut plain), 50);
            assert_eq!(scene.emit_with(&assets, &cam, &opts, &mut tail, &mut extras), 50);
            let (shared, bytes) = extras.shared();
            assert!(shared > 0 && bytes < shared * std::mem::size_of::<Instance>());
            assert_eq!(extras.slices() + tail.len(), plain.len());
            assert!(!tail.is_empty() && tail.iter().all(|s| s.anchor == [100.0; 2]));
            assert_eq!(extras.shared_ended(), Some(48));
            let mut expanded = extras.batch.expand();
            expanded.extend_from_slice(&tail);
            assert_eq!(bytemuck::cast_slice::<Instance, u8>(&plain), bytemuck::cast_slice::<Instance, u8>(&expanded));
        }
        scene.share_scenery = false;
        scene.emit_with(&assets, &cam, &opts, &mut tail, &mut extras);
        assert!(extras.is_empty());
        assert_eq!(extras.shared(), (0, 0));
        assert_eq!(extras.shared_ended(), None);
        assert_eq!(tail.len(), plain.len());
    }

    #[test]
    fn shared_scenery_skips_slabs_and_respects_per_object_overrides() {
        let assets = assets();
        let (cam, opts) = camera();
        let grass = || Object { def: assets.def("grass").unwrap(), pos: [100.0; 2], ..Object::default() };
        let objects = vec![
            grass(), Object { tint: [80, 90, 100], ..grass() }, Object { opacity: 0.5, ..grass() }, grass(),
            Object { solid: Some(Solid::Round(2.0)), ..grass() }, grass(),
        ];
        let mut scene = Scene::new(objects, [200.0; 2], None, Effects::default());
        scene.share_scenery = true;
        let (mut tail, mut extras) = (Vec::new(), Extras::default());
        scene.emit_with(&assets, &cam, &opts, &mut tail, &mut extras);
        let count = extras.slabs.len();
        assert!(count > 0);
        assert_eq!(extras.see_through.len(), count);
        assert_eq!(extras.shared().0, 2 * count);
        assert_eq!(tail.len(), 2 * count);
        assert!(tail[0].ltd[3] >= 0.0 && tail[count].ltd[3] < 0.0);
    }

    // Needs a graphics adapter. Exercise the real shader, including partial
    // blocks, equal depths, an ordinary walker and an empty frame after reuse.
    #[test]
    #[ignore]
    fn shared_scenery_matches_ordinary_pixels() {
        let assets = assets();
        let (mut cam, mut opts) = camera();
        let mut renderer = crate::app::headless(&assets, (400, 300)).unwrap();
        let objects = ["pine", "maple", "grass", "pine", "walker"].iter().enumerate().map(|(i, id)| Object {
            def: assets.def(id).unwrap(), pos: [80.0 + 8.0 * i as f32, 100.0],
            turn: i as f32 * 0.3, ..Object::default()
        }).collect();
        let mut scene = Scene::new(objects, [200.0; 2], None, Effects::default());
        let (mut instances, mut extras) = (Vec::new(), Extras::default());
        for (angle, spacing, top_first) in [(0.0, 1.0, true), (0.7, 1.4, false)] {
            cam.angle = angle;
            opts.spacing = spacing;
            opts.top_first = top_first;
            scene.update(0.1);
            let globals = crate::app::globals(&assets, &scene, &cam, true, true);
            renderer.draw(&globals, &[], &[], &[], None);
            let empty = renderer.read_picture();
            let mut draw = |shared| {
                scene.share_scenery = shared;
                scene.emit_with(&assets, &cam, &opts, &mut instances, &mut extras);
                assert_eq!(extras.shared().0 > 0, shared);
                renderer.set_extras(&extras);
                renderer.draw(&globals, &instances, &[], &[], None);
                renderer.read_picture()
            };
            let plain = draw(false);
            let shared = draw(true);
            assert!(plain == shared, "shared scenery changed pixels at angle {angle}");
            assert!(empty != plain);
            renderer.draw(&globals, &[], &[], &[], None);
            assert!(renderer.read_picture() == empty, "scenery leaked into the next frame");
        }
    }

    #[test]
    fn plain_objects_are_emitted_as_ever_and_leave_the_extras_empty() {
        let assets = assets();
        let (cam, opts) = camera();
        let objects = ["lantern", "pine", "gunship", "car"].iter().enumerate().map(|(n, id)| Object { def: assets.def(id).unwrap(), pos: [60.0 + n as f32 * 30.0, 100.0], turn: n as f32, phase: 0.3, ..Object::default() }).collect();
        let scene = Scene { time: 1.7, ..Scene::new(objects, [200.0, 200.0], None, Effects::default()) };
        let (mut plain, mut with, mut extras) = (Vec::new(), Vec::new(), Extras::default());
        assert_eq!(scene.emit(&assets, &cam, &opts, &mut plain), 4);
        assert_eq!(scene.emit_with(&assets, &cam, &opts, &mut with, &mut extras), 4);
        assert!(!plain.is_empty() && extras.is_empty());
        assert_eq!(bytemuck::cast_slice::<Instance, u8>(&plain), bytemuck::cast_slice::<Instance, u8>(&with));
    }

    #[test]
    fn see_through_tinted_and_tilted_objects_go_to_the_extras() {
        let assets = assets();
        let (cam, opts) = camera();
        let def = assets.def("lantern").unwrap();
        let at = |x: f32| Object { def, pos: [x, 100.0], ..Object::default() };
        let one = |o: Object| {
            let scene = Scene::new(vec![o], [200.0, 200.0], None, Effects::default());
            let (mut out, mut extras) = (Vec::new(), Extras::default());
            scene.emit_with(&assets, &cam, &opts, &mut out, &mut extras);
            (out, extras)
        };
        let (plain, _) = one(at(50.0));
        // upright: the same slices as a plain object's, each with the tint and the opacity
        let (out, extras) = one(Object { opacity: 0.5, tint: [10, 20, 30], ..at(50.0) });
        assert!(out.is_empty() && extras.slabs.is_empty());
        assert_eq!(extras.see_through.len(), plain.len());
        for (slab, slice) in extras.see_through.iter().zip(&plain) {
            assert_eq!(bytemuck::bytes_of(&slab.slice), bytemuck::bytes_of(slice));
            assert_eq!((slab.tint, slab.tilt), ([10, 20, 30, 128], [0.0; 4]));
        }
        // tinted and solid: with the solid slabs
        let (out, extras) = one(Object { tint: [255, 0, 0], ..at(50.0) });
        assert!(out.is_empty() && extras.see_through.is_empty());
        assert_eq!(extras.slabs.len(), plain.len());
        assert_eq!(extras.slabs[0].tint, [255, 0, 0, 255]);
        // not there at all
        let (out, extras) = one(Object { opacity: 0.0, ..at(50.0) });
        assert!(out.is_empty() && extras.is_empty());
        // plain `emit` knows none of this and draws the object solid
        let scene = Scene::new(vec![Object { opacity: 0.5, roll: 1.0, ..at(50.0) }], [200.0, 200.0], None, Effects::default());
        let mut out = Vec::new();
        scene.emit(&assets, &cam, &opts, &mut out);
        assert_eq!(bytemuck::cast_slice::<Instance, u8>(&out), bytemuck::cast_slice::<Instance, u8>(&plain));

        // tilted: one slab for every slice that has pixels, and shadows that grow from one slice's to every slice's
        let slices = plain.len() - 1;
        let shadows = |e: &Extras| e.slabs.iter().filter(|s| s.slice.misc[3] & FLAG_SHADOW != 0).count();
        let (out, barely) = one(Object { roll: 0.001, ..at(50.0) });
        assert!(out.is_empty() && barely.see_through.is_empty());
        assert_eq!((barely.slabs.len() - shadows(&barely), shadows(&barely)), (slices, 1));
        let (_, some) = one(Object { roll: 0.2, ..at(50.0) });
        assert!(shadows(&some) > 1 && shadows(&some) < slices, "{} of {slices}", shadows(&some));
        let (_, flat) = one(Object { pitch: PI / 2.0, tilt_at: 3.0, alt: 5.0, ..at(50.0) });
        assert_eq!((flat.slabs.len() - shadows(&flat), shadows(&flat)), (slices, slices));
        let slab = flat.slabs.iter().find(|s| s.slice.misc[3] & FLAG_SHADOW == 0 && s.tilt[3] == 4.0).unwrap();
        assert_eq!(slab.tilt[0], PI / 2.0);
        assert!((slab.more[2] - SLICE_THICK).abs() < 1e-4 && (slab.tilt[2] - 3.0 * SLICE_THICK).abs() < 1e-4, "a slice's thickness and the height it tilts about, in world px");
        assert_eq!(slab.more[3], 5.0, "raised by its altitude");
        // lying flat, every slab's middle is as high as the point it tilts about: 3 slices and the 5 px, and 1
        assert!(flat.slabs.iter().filter(|s| s.slice.misc[3] & FLAG_SHADOW == 0).all(|s| s.slice.misc[2] == 9));
        // a tilted see-through object: all of it with the see-through things
        let (_, ghost) = one(Object { roll: 1.0, opacity: 0.3, ..at(50.0) });
        assert!(ghost.slabs.is_empty() && ghost.see_through.len() > slices);
    }

    #[test]
    fn see_through_characters_go_to_the_extras_with_their_shadows() {
        let assets = assets();
        let (cam, _) = camera();
        let Some(sheet) = assets.sprites.sheets.iter().position(|s| !s.is_effect() && s.shadow > 0.0) else { return };
        let mut scene = Scene::new(Vec::new(), [200.0, 200.0], None, Effects::default());
        for a in [255, 128, 0] {
            scene.sprites.push(Sprite { tint: [200, 100, 50, a], ..Sprite::new(sheet, 0, [100.0, 100.0], 0.0) });
        }
        let (mut solid, mut effects, mut extras) = (Vec::new(), Vec::new(), Extras::default());
        scene.emit_sprites_with(&assets, &cam, &mut solid, &mut effects, &mut extras);
        // the sprite and its blob shadow each: solid, half there, and nothing for the one that is not there
        assert_eq!((solid.len(), extras.sprites.len(), effects.len()), (2, 2, 0));
        assert_eq!((solid[0].tint, solid[1].tint), ([200, 100, 50, 255], [0, 0, 0, 255]));
        assert_eq!((extras.sprites[0].tint, extras.sprites[1].tint), ([200, 100, 50, 128], [0, 0, 0, 128]));
        // without extras every character is solid, as before
        scene.emit_sprites(&assets, &cam, &mut solid, &mut effects);
        assert_eq!(solid.len(), 6);
        assert!(solid.iter().all(|s| s.tint[3] == 255));
    }

    #[test]
    fn frames_run_forwards_and_backwards() {
        let s = sheets(4);
        let at = |t: f32| frame(&s, t, 10.0).slices[0].x;
        assert_eq!([at(0.0), at(0.1), at(0.25), at(0.3), at(0.4)], [0, 1, 2, 3, 0]);
        // a negative clock: the frame before the first is the last, and so on round
        assert_eq!([at(-0.05), at(-0.15), at(-0.35), at(-0.45)], [3, 2, 0, 3]);
    }

    #[test]
    fn moving_parts_and_bob_follow_the_clock_backwards() {
        // curves loop, so a clock at -t reads the curve where one at loop - t does
        let def = ObjectDef {
            id: String::new(), of: String::new(), size: 1.0, pack: 0, w: 1, h: 1, count: 1, view: 1, pos: [0.0; 2], shadow_slice: 0, light_scale: 1, loop_secs: 2.0, fps: 1.0, rate: 2.0,
            bob: Some(vec![0.0, 1.0, 2.0, 3.0, 0.0]), sway: 0.0, solid: None, parts: Vec::new(), paints: Vec::new(), radius: 1.0, top: 1,
        };
        assert!((def.curve(&def.bob, -0.5) - def.curve(&def.bob, 1.5)).abs() < 1e-5);
        assert!((def.curve(&def.bob, anim_time(3.0, 0.0, -0.5)) - def.curve(&def.bob, 0.5)).abs() < 1e-5);
    }
}
