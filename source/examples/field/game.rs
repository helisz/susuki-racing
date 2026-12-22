//! A small game layer over the scene: fighters that run, dash and swing swords at each other.
//!
//! Nothing here draws. A `Game` owns `Actor`s and the static `collide::World`; every call to `update` it steps
//! them at a fixed 120 Hz and then writes what the renderer needs into the `Scene`: each actor's flat sprite (place,
//! facing, animation, flash), a grass pusher per living actor, effect bursts and camera shake. The player is
//! driven by an `Input`; enemies by a few lines of thought (`Brain`): walk up, wind up, swing.
//!
//! A hit takes health, knocks the victim back, flashes it white, throws sparks, a hit flash and blood, shakes the
//! camera and stops the game clock for a few ticks (hit-stop): actors freeze while particles and the shake go on.
//!
//! The player also has three skills. A guard raised just before a cut lands turns it aside and leaves whoever swung
//! it stunned. A whirl cuts everyone round the player, and a gale is a wave of wind that runs along the ground. The
//! last two cost spirit, which cuts that land and guards that hold give back.
//!
//! `Script` plays a fixed sequence of inputs and checks what happened, for the fight test (`--bench --scene fight-test`).

use susuki::assets::Assets;
use susuki::collide::{self, overlap, Arc, Circle, World};
use susuki::effects::Burst;
use crate::arena::Arena;
use susuki::scene::{facing, Motion, Object, Pusher, Scene, Sprite};
use std::f32::consts::PI;

#[path = "reel.rs"]
pub mod reel;

/// Seconds in one step of the game.
pub const TICK: f32 = 1.0 / 120.0;
const DASH_SPEED: f32 = 380.0;
const DASH_SECS: f32 = 0.16;
/// Seconds from the start of one dash to when the next may start.
const DASH_WAIT: f32 = 0.45;
const HURT_SECS: f32 = 0.28;
/// Ticks the game clock stands still after a hit, and after a hit that kills.
pub const HIT_STOP: u32 = 8;
const KILL_STOP: u32 = 16;
/// Seconds a press of slash or dash is remembered, so one made a moment early still counts.
const BUFFER: f32 = 0.15;
/// Px above the ground where swords meet bodies: where the slash arc and the sparks are drawn.
const CHEST: f32 = 14.0;
/// How fast knockback dies away: speed falls to 1/e in `1 / FRICTION` seconds.
const FRICTION: f32 = 8.0;
/// Seconds before the cut that the slash arc is thrown: the arc's picture takes that long to sweep to the front.
const ARC_LEAD: f32 = 0.09;
/// Seconds the slash arc's picture takes to play: it is at its widest, in front of the swinger, at the cut.
const ARC_SECS: f32 = 0.24;
/// Enemies that close with the player at one time; the rest wait their turn in a ring round the fight.
const FRONT: usize = 2;
/// Px from the player at which those waiting stand.
const RING: f32 = 62.0;
/// Seconds between one enemy starting a swing and the next being allowed to: their cuts come one after another.
const SWING_GAP: f32 = 0.55;
/// Part of a hit's knockback that still moves someone the hit does not stagger.
const SHOVE: f32 = 0.3;
/// Spirit: the most there can be, what the player starts with, and what a cut, a turned blow and a second give.
pub const SPIRIT: f32 = 3.0;
const SPIRIT_START: f32 = 2.0;
const SPIRIT_CUT: f32 = 0.25;
const SPIRIT_PARRY: f32 = 1.0;
const SPIRIT_REST: f32 = 0.04;
/// The whirl: seconds it takes, when in it the blade cuts, how often it goes round, and how it cuts.
const WHIRL_SECS: f32 = 0.5;
const WHIRL_CUTS: [f32; 2] = [0.12, 0.34];
const WHIRL_TURNS: f32 = 2.0;
const WHIRL: Blow = Blow { reach: 36.0, half_angle: PI, damage: 14.0, knockback: 190.0, spirit: 0.0, breaks: true };
/// Px a second the whirl's first cut throws: little, so that the second lands too.
const WHIRL_HOLD: f32 = 45.0;
/// The gale: seconds before it is let go and until the player is free again, then px a second, px it goes, and how
/// far to each side it reaches.
const GALE_WINDUP: f32 = 0.16;
const GALE_SECS: f32 = 0.36;
const GALE_SPEED: f32 = 300.0;
const GALE_RANGE: f32 = 210.0;
const GALE_RADIUS: f32 = 13.0;
const GALE: Blow = Blow { reach: 0.0, half_angle: 0.0, damage: 18.0, knockback: 260.0, spirit: 0.0, breaks: true };
/// The guard: seconds it is up, the part of that at the start in which it turns a blow aside, and seconds from one
/// guard to the next.
const GUARD_SECS: f32 = 0.4;
pub const PARRY_SECS: f32 = 0.24;
const GUARD_WAIT: f32 = 0.6;
/// Seconds someone whose blow was turned aside stands stunned.
pub const STUN_SECS: f32 = 1.1;
const PARRY_STOP: u32 = 10;
const PUSH_RADIUS: f32 = 30.0;
/// Over 1: the grass right beside a fighter lies flat, and the push is still felt further out.
const PUSH_STRENGTH: f32 = 1.5;

type V = [f32; 2];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: V, s: f32) -> V {
    [a[0] * s, a[1] * s]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}
/// `a` made length 1, or `or` when it has no length to speak of.
fn unit(a: V, or: V) -> V {
    let l = len(a);
    if l > 1e-4 { mul(a, 1.0 / l) } else { or }
}
pub use susuki::scene::screen_to_world;
fn world_to_screen(v: V, angle: f32) -> V {
    let (c, s) = (angle.cos(), angle.sin());
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// What the player wants this frame.
#[derive(Clone, Copy, Default)]
pub struct Input {
    /// Where to go, on the screen: x right, y down, any length up to 1 (longer is cut to 1).
    pub mv: V,
    /// Slash was pressed since the last frame (not: is held).
    pub slash: bool,
    /// Dash was pressed since the last frame.
    pub dash: bool,
    /// The skills pressed since the last frame, by `Skill`.
    pub skills: [bool; 3],
}

/// The player's skills, in the order of `Input::skills`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Skill {
    Whirl,
    Gale,
    Guard,
}

/// How a cut lands.
#[derive(Clone, Copy)]
struct Blow {
    reach: f32,
    half_angle: f32,
    damage: f32,
    knockback: f32,
    /// What the player gets for landing it.
    spirit: f32,
    /// It staggers whoever it hits, poise or not.
    breaks: bool,
}

/// A wave of wind on its way.
struct Gale {
    by: usize,
    pos: V,
    dir: V,
    gone: f32,
    /// Ticks it has run, and who it has hit: it passes through them and hits each once.
    ticks: u32,
    hit: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    Idle,
    Run,
    Slash,
    Dash,
    Hurt,
    Dead,
    Whirl,
    Gale,
    Guard,
}

impl State {
    /// Which of the six drawn animations shows it: the skills are drawn with the swing's.
    fn look(self) -> usize {
        match self {
            State::Whirl | State::Gale | State::Guard => State::Slash as usize,
            other => other as usize,
        }
    }
}

/// The numbers of one kind of fighter.
#[derive(Clone, Copy)]
pub struct Fighter {
    /// Id of its sprite sheet. Anims are found by name: idle, run, slash, dash, hurt, die (a missing one falls
    /// back to a near one).
    pub sheet: &'static str,
    /// Px a second.
    pub run: f32,
    pub radius: f32,
    pub health: f32,
    pub damage: f32,
    /// How far its sword reaches from its middle, in px, and the half-angle of the swing in radians.
    pub reach: f32,
    pub half_angle: f32,
    /// Seconds it stands with the sword back before the swing starts: the warning an enemy gives.
    pub hold: f32,
    /// Seconds from the start of the swing to the moment it cuts.
    pub windup: f32,
    /// Px a second it steps forward during the windup.
    pub lunge: f32,
    /// Px a second it throws whoever it hits.
    pub knockback: f32,
    /// Seconds after a hit has staggered it that further hits hurt but do not stagger: it cannot be held helpless
    /// by one hit after another, and swings back through them.
    pub poise: f32,
    /// Seconds after being hit that no other hit lands on it at all.
    pub mercy: f32,
}

pub const SWORDSMAN: Fighter =
    Fighter { sheet: "swordsman", run: 85.0, radius: 7.0, health: 100.0, damage: 12.0, reach: 26.0, half_angle: 1.1, hold: 0.0, windup: 0.16, lunge: 40.0, knockback: 150.0, poise: 0.0, mercy: 0.55 };
pub const BANDIT: Fighter =
    Fighter { sheet: "bandit", run: 58.0, radius: 7.0, health: 60.0, damage: 12.0, reach: 24.0, half_angle: 0.9, hold: 0.25, windup: 0.25, lunge: 55.0, knockback: 110.0, poise: 1.3, mercy: 0.0 };

/// What an enemy has in mind.
pub struct Brain {
    /// Px from the player at which it wakes up and comes over.
    pub aggro: f32,
    /// Seconds between the end of one swing and the start of the next.
    pub rest: f32,
    /// Seconds until it may swing again.
    wait: f32,
    /// Seconds it has been within reach of its prey without finding its place beside them.
    near: f32,
    /// It has seen the player (or felt their sword) and is after them; it gives up three times as far off as it woke.
    awake: bool,
    /// It is one of the `FRONT` that fight; the others wait in the ring.
    engaged: bool,
}

impl Brain {
    pub fn new(aggro: f32, rest: f32) -> Brain {
        Brain { aggro, rest, wait: 0.0, near: 0.0, awake: false, engaged: false }
    }
}

pub struct Actor {
    /// Drawn as a sprite stack: its object in the scene, the object for each state, and each one's frames and fps.
    pub body: Option<(usize, [usize; 6], [(usize, f32); 6])>,
    pub pos: V,
    /// Px a second.
    pub vel: V,
    /// The way it looks, in the world, length 1.
    pub facing: V,
    pub state: State,
    /// Seconds in `state`.
    pub state_time: f32,
    pub health: f32,
    /// Hit flash, 0..1; fades by itself.
    pub flash: f32,
    /// Actors on one team do not cut each other.
    pub team: u8,
    pub kind: Fighter,
    /// `None`: stands there (or is the player).
    pub brain: Option<Brain>,
    /// Index into `Scene::sprites`.
    pub sprite: usize,
    /// Anim of its sheet for each `State`, in the order of the enum.
    anims: [usize; 6],
    /// Seconds its slash animation takes: the swing ends then.
    slash_secs: f32,
    /// Px it stands tall: the heights it fills for collisions.
    height: f32,
    /// This swing has cut already, and its arc has been drawn.
    struck: bool,
    arced: bool,
    dash_wait: f32,
    /// Seconds left of `Fighter::poise` and of `Fighter::mercy`.
    poise: f32,
    mercy: f32,
    /// Seconds longer than usual that it stands hurt: its blow was turned aside.
    pub stun: f32,
    /// Cuts this whirl has made.
    cuts: usize,
}

impl Actor {
    fn enter(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            self.state_time = 0.0;
        }
    }

    pub fn alive(&self) -> bool {
        self.state != State::Dead
    }

    fn z(&self) -> [f32; 2] {
        [0.0, self.height]
    }
}

/// Something that happened, for whoever wants to know (the test script reads these; sound could).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    /// The moment a swing cuts, whether or not it reaches anybody.
    Swing { by: usize },
    Hit { by: usize, on: usize, died: bool },
    /// A swing that met no one but a solid object (index into `World::colliders`).
    Clang { by: usize, on: usize },
    Dash { by: usize },
    Whirl { by: usize },
    /// The wave leaves the blade.
    Gale { by: usize },
    /// The guard goes up.
    Guard { by: usize },
    /// `by` turned aside a blow of `on`.
    Parry { by: usize, on: usize },
    /// A skill was asked for without the spirit for it.
    Refused { by: usize },
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    /// `Game::ticks` when it happened.
    pub tick: u64,
    pub what: What,
}

pub struct Game {
    pub actors: Vec<Actor>,
    /// Index of the actor `Input` drives.
    pub player: usize,
    pub world: World,
    /// Seconds of game time: it stands still during hit-stop.
    pub time: f32,
    /// Steps taken, hit-stop ones not counted.
    pub ticks: u64,
    /// Steps skipped by hit-stop so far.
    pub frozen: u64,
    /// The last few hundred things that happened, oldest first.
    pub events: Vec<Event>,
    /// Ticks of hit-stop left.
    stop: u32,
    /// Seconds until an enemy may start a swing: see `SWING_GAP`.
    swing_wait: f32,
    /// Time handed to `update` and not yet stepped.
    owed: f32,
    /// The player's move in the world, and how long ago slash and dash were pressed (negative: not waiting).
    wish: V,
    want_slash: f32,
    want_dash: f32,
    want_skill: [f32; 3],
    /// What whirls and gales are paid with, 0 to `SPIRIT`.
    pub spirit: f32,
    /// Seconds until the guard may go up again.
    guard_wait: f32,
    gales: Vec<Gale>,
    /// Sprite sheets of the effects, where they exist: slash, spark, dust, blood, hit, petal.
    kinds: [Option<usize>; 6],
    /// Height of the slash sheet's arc above its pivot: the picture is turned about the pivot, so this is undone.
    slash_rise: f32,
    /// The camera's turn at the last `update`: `sync` lays the dead out by how the picture shows them.
    cam_angle: f32,
    /// Kept between ticks so a step allocates nothing: the living actors and their circles.
    living: Vec<usize>,
    circles: Vec<Circle>,
}

impl Game {
    pub fn new(assets: &Assets, world: World) -> Game {
        let set = &assets.sprites;
        let kinds = ["slash", "spark", "dust", "blood", "hit", "petal"].map(|id| set.sheet(id));
        Game {
            actors: Vec::new(),
            player: 0,
            world,
            time: 0.0,
            ticks: 0,
            frozen: 0,
            events: Vec::new(),
            stop: 0,
            swing_wait: 0.0,
            owed: 0.0,
            wish: [0.0, 0.0],
            want_slash: -1.0,
            want_dash: -1.0,
            want_skill: [-1.0; 3],
            spirit: SPIRIT_START,
            guard_wait: 0.0,
            gales: Vec::new(),
            kinds,
            slash_rise: kinds[0].map_or(0.0, |k| set.sheets[k].height),
            cam_angle: 0.0,
            living: Vec::new(),
            circles: Vec::new(),
        }
    }

    /// The fight test's cast in its arena: the player, and a bandit with no brain that stands and takes it.
    /// Returns the game and the bandit's index.
    pub fn fight_test(assets: &Assets, scene: &mut Scene, arena: &Arena) -> Result<(Game, usize), String> {
        let mut game = Game::new(assets, World::from_scene(assets, scene, 1.0));
        game.player = game.spawn(assets, scene, &SWORDSMAN, arena.player, 0, None)?;
        let dummy = game.spawn(assets, scene, &BANDIT, arena.dummy, 1, None)?;
        game.actors[dummy].facing = [-1.0, 0.0];
        game.sync(scene);
        Ok((game, dummy))
    }

    /// The field's cast: the player on the path and bandits that come for anyone who gets near.
    pub fn field(assets: &Assets, scene: &mut Scene, stage: crate::field::Stage) -> Result<(Game, Auto), String> {
        let mut colliders = World::from_scene(assets, scene, 1.0).colliders;
        colliders.extend(stage.extra);
        let mut game = Game::new(assets, World::new(colliders));
        game.player = game.spawn(assets, scene, &SWORDSMAN, stage.player, 0, None)?;
        game.actors[game.player].facing = [0.0, -1.0];
        for (n, at) in stage.bandits.iter().enumerate() {
            let i = game.spawn(assets, scene, &BANDIT, *at, 1, Some(Brain::new(150.0, 0.9 + n as f32 * 0.15)))?;
            game.actors[i].facing = unit(sub(stage.player, *at), [0.0, 1.0]);
        }
        game.sync(scene);
        Ok((game, Auto::new(stage.route)))
    }

    /// Adds a fighter and its sprite. If `pos` is inside something solid it starts at the nearest clear place.
    pub fn spawn(&mut self, assets: &Assets, scene: &mut Scene, kind: &Fighter, pos: V, team: u8, brain: Option<Brain>) -> Result<usize, String> {
        let sheet_index = assets.sprites.sheet(kind.sheet).ok_or_else(|| format!("the game needs a sprite sheet called {}", kind.sheet))?;
        let sheet = &assets.sprites.sheets[sheet_index];
        let pick = |names: &[&str]| names.iter().find_map(|n| sheet.anim(n)).unwrap_or(0);
        let anims = [pick(&["idle"]), pick(&["run", "idle"]), pick(&["slash", "idle"]), pick(&["dash", "run", "idle"]), pick(&["hurt", "idle"]), pick(&["die", "hurt", "idle"])];
        let height = sheet.height.max(8.0);
        let pos = self.world.push_out(pos, kind.radius, [0.0, height]);
        // A fighter is drawn as a sprite stack if the assets have its stacks (`swordsman-idle`, `-run`, `-slash`,
        // `-dash`, `-hurt`, `-die`: one object per animation, a missing one falls back like the anims), and as
        // its flat sprite otherwise. The flat sheet still gives the swing its length and the body its height.
        let stack = |names: &[&str]| names.iter().find_map(|n| assets.def(&format!("{}-{n}", kind.sheet)));
        let body = stack(&["idle"]).map(|idle| {
            let or = |names: &[&str]| stack(names).unwrap_or(idle);
            let defs = [idle, or(&["run"]), or(&["slash"]), or(&["dash", "run"]), or(&["hurt"]), or(&["die", "hurt"])];
            scene.objects.push(Object { def: idle, paint: 0, pos, turn: 0.0, alt: 0.0, phase: 0.0, motion: Motion::Free, sway: None, flash: 0.0, solid: None, scale: 1.0, ..Object::default() });
            // frames and frames a second of each, to stop the ones that play once on their last frame
            let lens = defs.map(|d| (assets.defs[d].paints[0].frames.len(), assets.defs[d].fps.max(0.01)));
            (scene.objects.len() - 1, defs, lens)
        });
        let sprite = if body.is_some() {
            usize::MAX
        } else {
            scene.sprites.push(Sprite::new(sheet_index, anims[0], pos, 0.0));
            scene.sprites.len() - 1
        };
        self.actors.push(Actor {
            body,
            pos,
            vel: [0.0, 0.0],
            facing: [0.0, 1.0],
            state: State::Idle,
            state_time: 0.0,
            health: kind.health,
            flash: 0.0,
            team,
            kind: *kind,
            brain,
            sprite,
            anims,
            slash_secs: sheet.anims[anims[2]].secs().clamp(kind.windup + 0.1, 0.8),
            height,
            struck: false,
            arced: false,
            dash_wait: 0.0,
            poise: 0.0,
            mercy: 0.0,
            stun: 0.0,
            cuts: 0,
        });
        Ok(self.actors.len() - 1)
    }

    /// Where a camera following the player should look: a little ahead of them.
    pub fn focus(&self) -> V {
        self.actors.get(self.player).map_or([0.0, 0.0], |p| add(p.pos, mul(p.facing, 10.0)))
    }

    /// Ticks of hit-stop still to run.
    pub fn stopped(&self) -> u32 {
        self.stop
    }

    /// Takes `dt` seconds of real time: steps the game as many whole ticks as that makes (none of them moving
    /// anything while a hit-stop lasts), then writes the actors into the scene. Call it after `Scene::update`.
    /// `cam_angle` is the camera's turn, which says where "up on the screen" is in the world.
    pub fn update(&mut self, scene: &mut Scene, input: &Input, cam_angle: f32, dt: f32) {
        let mv = if len(input.mv) > 1.0 { unit(input.mv, [0.0, 0.0]) } else { input.mv };
        self.wish = screen_to_world(mv, cam_angle);
        self.cam_angle = cam_angle;
        if input.slash {
            self.want_slash = 0.0;
        }
        if input.dash {
            self.want_dash = 0.0;
        }
        for (want, _) in self.want_skill.iter_mut().zip(input.skills).filter(|(_, pressed)| *pressed) {
            *want = 0.0;
        }
        self.owed += dt;
        // the small allowance keeps 1/60 s from being one tick now and three the next
        while self.owed >= TICK - 1e-5 {
            self.owed -= TICK;
            if self.stop > 0 {
                self.stop -= 1;
                self.frozen += 1;
                continue;
            }
            self.step(scene, cam_angle);
        }
        self.sync(scene);
    }

    /// How near each of the player's abilities is to being ready, 0..1: strike, dash, guard, whirl, gale.
    pub fn ready(&self) -> [f32; 5] {
        let dash = self.actors.get(self.player).map_or(0.0, |p| 1.0 - p.dash_wait / DASH_WAIT);
        [1.0, dash, 1.0 - self.guard_wait / GUARD_WAIT, self.spirit, self.spirit].map(|v| v.clamp(0.0, 1.0))
    }

    /// The enemy who is about to cut the player: a guard raised now would turn the blow aside, or nearly.
    pub fn threat(&self) -> Option<&Actor> {
        let p = self.actors.get(self.player).filter(|p| p.alive())?;
        let close = |a: &&Actor| a.alive() && a.team != p.team && a.state == State::Slash && !a.struck && len(sub(a.pos, p.pos)) < a.kind.reach + p.kind.radius + 14.0;
        self.actors.iter().filter(close).min_by(|a, b| b.state_time.total_cmp(&a.state_time))
    }

    /// Px to the nearest enemy, and how many a whirl would reach.
    pub fn company(&self) -> (f32, usize) {
        let Some(p) = self.actors.get(self.player) else { return (f32::MAX, 0) };
        let far = self.actors.iter().filter(|a| a.alive() && a.team != p.team).map(|a| len(sub(a.pos, p.pos)));
        far.fold((f32::MAX, 0), |(near, n), d| (near.min(d), n + (d < WHIRL.reach) as usize))
    }

    fn note(&mut self, what: What) {
        if self.events.len() >= 512 {
            self.events.drain(..256);
        }
        self.events.push(Event { tick: self.ticks, what });
    }

    fn step(&mut self, scene: &mut Scene, cam_angle: f32) {
        let dt = TICK;
        self.ticks += 1;
        self.time += dt;
        self.spirit = (self.spirit + SPIRIT_REST * dt).min(SPIRIT);
        self.guard_wait -= dt;
        for wait in [&mut self.want_slash, &mut self.want_dash].into_iter().chain(&mut self.want_skill) {
            if *wait >= 0.0 {
                *wait += dt;
                if *wait > BUFFER {
                    *wait = -1.0;
                }
            }
        }
        let prey = self.actors.get(self.player).filter(|p| p.alive()).map(|p| p.pos);
        let right = screen_to_world([1.0, 0.0], cam_angle);
        self.swing_wait -= dt;
        self.engage(prey);
        let (mut strikes, mut arcs) = (Vec::new(), Vec::new());
        let (mut whirls, mut loosed) = (Vec::new(), Vec::new());
        let skilled = self.start_skill();
        for i in 0..self.actors.len() {
            // what it wants: where to go (length up to 1), to slash, to dash
            let (wish, slash, dash) = if i == self.player {
                (self.wish, self.want_slash >= 0.0, self.want_dash >= 0.0)
            } else {
                let wants = think(&mut self.actors[i], prey, right, if i % 2 == 0 { 1.0 } else { -1.0 }, self.swing_wait <= 0.0, dt);
                if wants.1 {
                    self.swing_wait = SWING_GAP;
                }
                wants
            };
            // a skill that starts on this tick goes before a swing or a dash
            let (slash, dash) = (slash && !(skilled && i == self.player), dash && !(skilled && i == self.player));
            let moving = len(wish) > 0.1;
            let mut dust = false;
            let a = &mut self.actors[i];
            a.state_time += dt;
            a.dash_wait -= dt;
            a.poise -= dt;
            a.mercy -= dt;
            a.flash = (a.flash - 4.0 * dt).max(0.0);
            let free = matches!(a.state, State::Idle | State::Run);
            // a dash may also cut short what is left of a swing once it has cut
            let dashing = dash && a.dash_wait <= 0.0 && (free || (a.state == State::Slash && a.struck));
            if dashing {
                a.facing = unit(wish, a.facing);
                a.enter(State::Dash);
                a.dash_wait = DASH_WAIT;
                dust = true;
            } else if free && slash {
                a.facing = unit(wish, a.facing);
                (a.struck, a.arced) = (false, false);
                a.enter(State::Slash);
            }
            if i == self.player {
                if a.state == State::Dash && a.state_time == 0.0 {
                    self.want_dash = -1.0;
                    self.note(What::Dash { by: i });
                } else if a.state == State::Slash && a.state_time == 0.0 {
                    self.want_slash = -1.0;
                    self.aim(i);
                }
            }
            let a = &mut self.actors[i];
            match a.state {
                State::Idle | State::Run => {
                    let ease = (18.0 * dt).min(1.0);
                    a.vel = add(a.vel, mul(sub(mul(wish, a.kind.run), a.vel), ease));
                    if moving {
                        // one who waits in the ring paces sideways with its eyes on the player
                        let watching = a.brain.as_ref().is_some_and(|b| b.awake && !b.engaged);
                        a.facing = match (watching, prey) {
                            (true, Some(prey)) => unit(sub(prey, a.pos), a.facing),
                            _ => unit(wish, a.facing),
                        };
                    }
                    a.enter(if moving { State::Run } else { State::Idle });
                }
                State::Slash => {
                    let t = a.state_time - a.kind.hold;
                    let lunge = if t >= 0.0 && t < a.kind.windup { a.kind.lunge } else { 0.0 };
                    a.vel = add(a.vel, mul(sub(mul(a.facing, lunge), a.vel), (20.0 * dt).min(1.0)));
                    if t >= a.kind.windup - ARC_LEAD && !a.arced {
                        a.arced = true;
                        arcs.push(i);
                    }
                    if t >= a.kind.windup && !a.struck {
                        a.struck = true;
                        strikes.push(i);
                    }
                    if t >= a.slash_secs {
                        a.enter(State::Idle);
                    }
                }
                State::Dash => {
                    a.vel = mul(a.facing, DASH_SPEED);
                    if a.state_time >= DASH_SECS {
                        // landing: nearly all the speed goes into the ground
                        a.vel = mul(a.vel, 0.2);
                        a.enter(State::Idle);
                        dust = true;
                    }
                }
                State::Hurt => {
                    a.vel = mul(a.vel, (-FRICTION * dt).exp());
                    if a.state_time >= HURT_SECS + a.stun {
                        a.stun = 0.0;
                        a.enter(State::Idle);
                    }
                }
                State::Whirl => {
                    a.vel = add(a.vel, mul(sub(mul(wish, a.kind.run * 0.6), a.vel), (14.0 * dt).min(1.0)));
                    if WHIRL_CUTS.get(a.cuts).is_some_and(|&at| a.state_time >= at) {
                        a.cuts += 1;
                        whirls.push(i);
                    }
                    // the arc is thrown again and again as the blade comes round
                    if self.ticks % 7 == 0 {
                        arcs.push(i);
                    }
                    dust |= a.cuts == 1 && a.state_time - dt < WHIRL_CUTS[0];
                    if a.state_time >= WHIRL_SECS {
                        a.enter(State::Idle);
                    }
                }
                State::Gale => {
                    a.vel = mul(a.vel, (-FRICTION * 2.0 * dt).exp());
                    if a.state_time >= GALE_WINDUP && !a.struck {
                        a.struck = true;
                        // it leans back from what it lets go
                        a.vel = mul(a.facing, -60.0);
                        loosed.push(i);
                        arcs.push(i);
                        dust = true;
                    }
                    if a.state_time >= GALE_SECS {
                        a.enter(State::Idle);
                    }
                }
                State::Guard => {
                    a.vel = mul(a.vel, (-FRICTION * 2.0 * dt).exp());
                    if a.state_time >= GUARD_SECS {
                        a.enter(State::Idle);
                    }
                }
                State::Dead => a.vel = mul(a.vel, (-FRICTION * dt).exp()),
            }
            let moved = self.world.move_circle(a.pos, mul(a.vel, dt), a.kind.radius, a.z());
            a.pos = moved.pos;
            if let Some(n) = moved.hit {
                // what is left of the speed runs along the wall
                let into = dot(a.vel, n);
                if into < 0.0 {
                    a.vel = sub(a.vel, mul(n, into));
                }
            }
            if let (true, Some(kind)) = (dust, self.kinds[2]) {
                scene.effects.burst(kind, a.pos, 0.0, 5);
            }
        }

        // the living keep out of each other, then out of the walls that pushed them into
        let (mut living, mut circles) = (std::mem::take(&mut self.living), std::mem::take(&mut self.circles));
        living.clear();
        living.extend((0..self.actors.len()).filter(|&i| self.actors[i].alive()));
        circles.clear();
        circles.extend(living.iter().map(|&i| Circle { pos: self.actors[i].pos, r: self.actors[i].kind.radius, z: self.actors[i].z() }));
        if collide::separate(&mut circles) > 0 {
            for (c, &i) in circles.iter().zip(&living) {
                let a = &mut self.actors[i];
                a.pos = self.world.move_circle(a.pos, sub(c.pos, a.pos), c.r, c.z).pos;
            }
        }
        (self.living, self.circles) = (living, circles);

        for i in arcs {
            let a = &self.actors[i];
            let (pos, face) = (a.pos, turned(a.facing, spun(a)));
            self.arc(scene, pos, face, cam_angle, ARC_SECS, 1.0);
        }
        for i in whirls {
            if self.actors[i].state == State::Whirl {
                let last = self.actors[i].cuts == WHIRL_CUTS.len();
                self.strike(scene, i, Blow { knockback: if last { WHIRL.knockback } else { WHIRL_HOLD }, ..WHIRL });
            }
        }
        for i in loosed {
            let a = &self.actors[i];
            self.gales.push(Gale { by: i, pos: add(a.pos, mul(a.facing, 8.0)), dir: a.facing, gone: 0.0, ticks: 0, hit: Vec::new() });
            scene.shake.kick(1.5);
            self.note(What::Gale { by: i });
        }
        self.run_gales(scene, cam_angle);
        for i in strikes {
            // a swing whose owner was cut down or staggered earlier in this same tick does not land
            if self.actors[i].state == State::Slash {
                let k = self.actors[i].kind;
                self.strike(scene, i, Blow { reach: k.reach, half_angle: k.half_angle, damage: k.damage, knockback: k.knockback, spirit: SPIRIT_CUT, breaks: false });
            }
        }
    }

    /// Starts the skill the player asked for, if they are free to and can pay for it.
    fn start_skill(&mut self) -> bool {
        let i = self.player;
        let Some(a) = self.actors.get(i) else { return false };
        // like a dash, a skill may cut short what is left of a swing once it has cut
        if !(matches!(a.state, State::Idle | State::Run) || (a.state == State::Slash && a.struck)) {
            return false;
        }
        let pos = a.pos;
        for (n, skill) in [Skill::Whirl, Skill::Gale, Skill::Guard].into_iter().enumerate() {
            if self.want_skill[n] < 0.0 {
                continue;
            }
            if skill == Skill::Guard {
                // pressed early, it goes up as soon as it may
                if self.guard_wait > 0.0 {
                    continue;
                }
                self.guard_wait = GUARD_WAIT;
            } else if self.spirit < 1.0 {
                self.want_skill[n] = -1.0;
                self.note(What::Refused { by: i });
                continue;
            } else {
                self.spirit -= 1.0;
            }
            self.want_skill = [-1.0; 3];
            (self.want_slash, self.want_dash) = (-1.0, -1.0);
            let wish = self.wish;
            let a = &mut self.actors[i];
            a.facing = unit(wish, a.facing);
            (a.state_time, a.struck, a.arced, a.cuts) = (0.0, false, false, 0);
            match skill {
                Skill::Whirl => {
                    a.state = State::Whirl;
                    // hits hurt, but do not stop it
                    a.poise = WHIRL_SECS;
                    self.note(What::Whirl { by: i });
                }
                Skill::Gale => {
                    a.state = State::Gale;
                    self.aim_within(i, GALE_RANGE * 0.8, 0.8);
                }
                Skill::Guard => {
                    a.state = State::Guard;
                    // it turns to whoever is about to cut, or else to the nearest
                    let team = a.team;
                    let key = |o: &Actor| len(sub(o.pos, pos)) + if o.state == State::Slash && !o.struck { 0.0 } else { 100.0 };
                    let threat = self.actors.iter().filter(|o| o.alive() && o.team != team && len(sub(o.pos, pos)) < 70.0);
                    if let Some(at) = threat.min_by(|a, b| key(a).total_cmp(&key(b))).map(|o| o.pos) {
                        self.actors[i].facing = unit(sub(at, pos), self.actors[i].facing);
                    }
                    self.note(What::Guard { by: i });
                }
            }
            return true;
        }
        false
    }

    /// Moves the gales on by a tick: each runs along the ground until it has gone its way or meets something solid.
    fn run_gales(&mut self, scene: &mut Scene, cam_angle: f32) {
        let mut gales = std::mem::take(&mut self.gales);
        gales.retain_mut(|g| {
            let moved = self.world.move_circle(g.pos, mul(g.dir, GALE_SPEED * TICK), 5.0, [0.0, 24.0]);
            g.pos = moved.pos;
            g.gone += GALE_SPEED * TICK;
            g.ticks += 1;
            let team = self.actors[g.by].team;
            for j in 0..self.actors.len() {
                let v = &self.actors[j];
                if v.team == team || !v.alive() || v.mercy > 0.0 || g.hit.contains(&j) || len(sub(v.pos, g.pos)) > GALE_RADIUS + v.kind.radius {
                    continue;
                }
                g.hit.push(j);
                self.hit(scene, g.by, j, GALE, sub(g.pos, mul(g.dir, 20.0)));
            }
            // a blade of wind, drawn anew as it goes, with what it tears up behind it
            if g.ticks % 6 == 1 {
                self.arc(scene, g.pos, g.dir, cam_angle, 0.16, 1.0 + 0.5 * g.gone / GALE_RANGE);
            }
            for (kind, every, count) in [(self.kinds[2], 5, 2), (self.kinds[5], 7, 2)] {
                if let (Some(kind), true) = (kind, g.ticks % every == 0) {
                    let shape = Burst { dir: g.dir, cone: 0.9, speed: [30.0, 130.0], scatter: GALE_RADIUS, ..scene.effects.preset(kind) };
                    scene.effects.burst_with(kind, g.pos, 4.0, count, &shape);
                }
            }
            if moved.hit.is_some() {
                if let Some(dust) = self.kinds[2] {
                    scene.effects.burst(dust, g.pos, 6.0, 10);
                }
                return false;
            }
            g.gone < GALE_RANGE
        });
        self.gales = gales;
    }

    /// Chooses who fights: the `FRONT` nearest enemies that are awake close with the player and keep at it until
    /// they fall or lose them; when one falls the nearest of those waiting takes its place.
    fn engage(&mut self, prey: Option<V>) {
        let mut front = 0;
        for a in &mut self.actors {
            let alive = a.alive();
            if let Some(b) = &mut a.brain {
                b.engaged &= alive && b.awake && prey.is_some();
                front += b.engaged as usize;
            }
        }
        let Some(prey) = prey else { return };
        while front < FRONT {
            let waiting = self.actors.iter().enumerate().filter(|(_, a)| a.alive() && a.brain.as_ref().is_some_and(|b| b.awake && !b.engaged));
            let Some((i, _)) = waiting.min_by(|a, b| len(sub(a.1.pos, prey)).total_cmp(&len(sub(b.1.pos, prey)))) else { break };
            if let Some(b) = &mut self.actors[i].brain {
                b.engaged = true;
            }
            front += 1;
        }
    }

    /// Turns a player who is starting a swing toward an enemy that is near and roughly ahead, so a swing with
    /// the keyboard's eight directions still lands.
    fn aim(&mut self, i: usize) {
        // within about 70 degrees of where they look
        self.aim_within(i, self.actors[i].kind.reach * 1.5, 0.34);
    }

    /// The same for any distance, and for enemies whose direction has at least this cosine with where they look.
    fn aim_within(&mut self, i: usize, reach: f32, cos: f32) {
        let (pos, face, team) = (self.actors[i].pos, self.actors[i].facing, self.actors[i].team);
        let mut best: Option<(f32, V)> = None;
        for other in self.actors.iter().filter(|o| o.alive() && o.team != team) {
            let d = sub(other.pos, pos);
            let l = len(d);
            if l > 1e-3 && l < reach && dot(d, face) > l * cos && best.is_none_or(|b| l < b.0) {
                best = Some((l, mul(d, 1.0 / l)));
            }
        }
        if let Some((_, dir)) = best {
            self.actors[i].facing = dir;
        }
    }

    /// Throws the slash arc of a swing at `pos` that faces `face`.
    fn arc(&self, scene: &mut Scene, pos: V, face: V, cam_angle: f32, secs: f32, size: f32) {
        let Some(kind) = self.kinds[0] else { return };
        // The picture shows an arc in front of somebody facing down the screen, so it is turned to where the
        // swinger faces on screen. It turns about its pivot, which is at the feet while the arc is drawn
        // `slash_rise` px above them: the lift and a step sideways put the arc's middle back at chest height.
        let spin = facing(world_to_screen(face, cam_angle));
        let rise = self.slash_rise * size;
        let aside = screen_to_world([-rise * spin.sin(), 0.0], cam_angle);
        let shape = Burst { angle: spin, life: [secs, secs], size: [size, size], ..scene.effects.preset(kind) };
        scene.effects.burst_with(kind, add(pos, aside), CHEST - rise * spin.cos(), 1, &shape);
    }

    /// The moment actor `i`'s swing cuts: hits whoever it reaches.
    fn strike(&mut self, scene: &mut Scene, i: usize, blow: Blow) {
        let a = &self.actors[i];
        let (team, pos, face) = (a.team, a.pos, a.facing);
        let arc = Arc { origin: pos, dir: face, reach: blow.reach, half_angle: blow.half_angle, z: a.z() };
        self.note(What::Swing { by: i });
        let mut any = false;
        for j in 0..self.actors.len() {
            let v = &self.actors[j];
            // a dash goes through swords
            if j == i || v.team == team || !v.alive() || v.state == State::Dash || v.mercy > 0.0 || !overlap(v.z(), arc.z) {
                continue;
            }
            if arc.hits_circle(v.pos, v.kind.radius) {
                if v.state == State::Guard && v.state_time <= PARRY_SECS {
                    self.parry(scene, j, i);
                } else {
                    self.hit(scene, i, j, blow, pos);
                }
                any = true;
            }
        }
        if !any && blow.half_angle < PI {
            if let Some(&on) = self.world.arc_hits(&arc).first() {
                // steel on stone: sparks thrown back at the swinger from where the blade stops
                let c = &self.world.colliders[on];
                let at = add(pos, mul(face, (c.distance(pos).max(0.0) + 1.0).min(arc.reach)));
                if let Some(kind) = self.kinds[1] {
                    let shape = Burst { dir: mul(face, -1.0), cone: 1.0, ..scene.effects.preset(kind) };
                    scene.effects.burst_with(kind, at, CHEST, 5, &shape);
                }
                scene.shake.kick(1.5);
                self.note(What::Clang { by: i, on });
            }
        }
    }

    /// `by`'s guard meets `on`'s blow: `on` is thrown back stunned, and `by` is free to answer at once.
    fn parry(&mut self, scene: &mut Scene, by: usize, on: usize) {
        let (from, face) = (self.actors[by].pos, self.actors[by].facing);
        let v = &mut self.actors[on];
        let away = unit(sub(v.pos, from), face);
        v.vel = mul(away, 90.0);
        (v.state, v.state_time, v.stun, v.poise, v.flash) = (State::Hurt, 0.0, STUN_SECS, 0.0, 0.8);
        v.struck = true;
        let at = add(from, mul(away, 10.0));
        let p = &mut self.actors[by];
        p.enter(State::Idle);
        p.mercy = p.mercy.max(0.35);
        if by == self.player {
            self.spirit = (self.spirit + SPIRIT_PARRY).min(SPIRIT);
            self.guard_wait = 0.0;
        }
        self.stop = self.stop.max(PARRY_STOP);
        scene.shake.kick(2.5);
        if let Some(spark) = self.kinds[1] {
            let shape = Burst { dir: away, cone: 2.2, speed: [50.0, 150.0], ..scene.effects.preset(spark) };
            scene.effects.burst_with(spark, at, CHEST + 2.0, 16, &shape);
        }
        if let Some(flash) = self.kinds[4] {
            scene.effects.burst(flash, at, CHEST + 2.0, 1);
        }
        self.note(What::Parry { by, on });
    }

    /// `kind` lands on `on`, who is thrown away from `from`.
    fn hit(&mut self, scene: &mut Scene, by: usize, on: usize, kind: Blow, from: V) {
        let face = self.actors[by].facing;
        if by == self.player {
            self.spirit = (self.spirit + kind.spirit).min(SPIRIT);
        }
        let v = &mut self.actors[on];
        let died = v.health <= kind.damage;
        // someone with poise left takes the hit standing: it hurts, it shoves, it does not stop what they are doing
        let stagger = died || v.poise <= 0.0 || kind.breaks;
        // a swing that is cut short never cuts: if its arc is already in the air (it is thrown ARC_LEAD early), take
        // it back
        if let (true, true, Some(slash)) = (stagger, v.state == State::Slash && v.arced && !v.struck, self.kinds[0]) {
            let at = v.pos;
            scene.effects.particles.retain(|p| !(p.kind == slash && p.age <= ARC_LEAD + 2.0 * TICK && len(sub(p.pos, at)) < 48.0));
        }
        let away = unit(sub(v.pos, from), face);
        v.health = (v.health - kind.damage).max(0.0);
        v.flash = 1.0;
        v.mercy = v.kind.mercy;
        if stagger {
            v.vel = mul(away, kind.knockback);
            v.struck = true;
            v.state = if died { State::Dead } else { State::Hurt };
            v.state_time = 0.0;
            v.stun = 0.0;
            v.poise = v.kind.poise;
        } else {
            v.vel = add(v.vel, mul(away, kind.knockback * SHOVE));
        }
        if let Some(brain) = &mut v.brain {
            // a cut wakes whoever it lands on, and they answer it soon
            brain.awake = true;
            brain.wait = brain.wait.min(0.2);
        }
        let at = v.pos;
        self.stop = self.stop.max(if died { KILL_STOP } else { HIT_STOP });
        scene.shake.kick(if died { 4.0 } else { 2.0 });
        let fx = &mut scene.effects;
        if let Some(spark) = self.kinds[1] {
            let shape = Burst { dir: away, cone: 0.8, ..fx.preset(spark) };
            fx.burst_with(spark, at, CHEST, 8, &shape);
        }
        if let Some(blood) = self.kinds[3] {
            let shape = Burst { dir: away, cone: 1.0, ..fx.preset(blood) };
            fx.burst_with(blood, at, CHEST, if died { 12 } else { 6 }, &shape);
        }
        if let Some(flash) = self.kinds[4] {
            fx.burst(flash, at, CHEST, 1);
        }
        self.note(What::Hit { by, on, died });
    }

    /// Writes the actors into the scene: their sprites, and a pusher for each one alive and each gale (the player
    /// first, then the gales, since only the first 16 pushers reach the GPU).
    fn sync(&self, scene: &mut Scene) {
        scene.pushers.clear();
        let push = |a: &Actor| Pusher { pos: a.pos, radius: PUSH_RADIUS, strength: PUSH_STRENGTH };
        scene.pushers.extend(self.actors.get(self.player).filter(|a| a.alive()).map(push));
        scene.pushers.extend(self.gales.iter().map(|g| Pusher { pos: g.pos, radius: PUSH_RADIUS * 1.3, strength: PUSH_STRENGTH * 1.4 }));
        scene.pushers.extend(self.actors.iter().enumerate().filter(|(i, a)| *i != self.player && a.alive()).map(|(_, a)| push(a)));
        let now = scene.time;
        for a in &self.actors {
            // the sword is held back through an enemy's warning, then the swing plays; during the warning it glints
            // the skills are shown with the swing: the whirl has the blade out all the way round, the guard holds it up
            let time = match a.state {
                State::Slash => (a.state_time - a.kind.hold).max(0.0),
                State::Whirl => a.kind.windup,
                State::Guard => a.state_time.min(a.kind.windup * 0.6),
                _ => a.state_time,
            };
            let tell = match a.state {
                State::Slash if a.state_time < a.kind.hold => 0.35,
                State::Guard if a.state_time < PARRY_SECS => 0.3,
                // stunned: it blinks until it is over
                State::Hurt if a.stun > 0.0 => 0.15 + 0.15 * (a.state_time * 16.0).sin(),
                _ => 0.0,
            };
            let face = turned(a.facing, spun(a));
            if let Some((index, defs, lens)) = a.body {
                let Some(o) = scene.objects.get_mut(index) else { continue };
                let def = lens[a.state.look()];
                o.def = defs[a.state.look()];
                o.pos = a.pos;
                o.turn = facing(face);
                // standing and running go round and round; everything else plays once and stays on its last frame
                let shown = if matches!(a.state, State::Idle | State::Run) { time } else { time.min((def.0 as f32 - 0.5) / def.1) };
                o.phase = shown - now;
                o.flash = a.flash.max(tell);
                continue;
            }
            let Some(s) = scene.sprites.get_mut(a.sprite) else { continue };
            s.pos = a.pos;
            s.turn = facing(face);
            s.tint = [255; 4];
            if a.state == State::Dead {
                // A body that falls straight up or down the picture lies like a standing figure: it falls an eighth
                // of a turn to one side instead. And once it is down it goes dark, so the dead are not taken for
                // the living.
                let on_screen = world_to_screen(a.facing, self.cam_angle);
                if on_screen[0].abs() < 0.38 {
                    s.turn += if on_screen[0] < 0.0 { 0.785 } else { -0.785 };
                }
                let k = ((a.state_time - 0.45) / 0.6).clamp(0.0, 1.0);
                s.tint = [(255.0 - 105.0 * k) as u8, (255.0 - 115.0 * k) as u8, (255.0 - 95.0 * k) as u8, 255];
            }
            s.anim = a.anims[a.state.look()];
            s.time = time;
            s.flash = a.flash.max(tell);
        }
    }
}

/// How far a whirling fighter has turned past where it faces, in radians.
fn spun(a: &Actor) -> f32 {
    if a.state == State::Whirl { a.state_time / WHIRL_SECS * WHIRL_TURNS * 2.0 * PI } else { 0.0 }
}

fn turned(v: V, by: f32) -> V {
    let (s, c) = by.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// An enemy's thoughts for one tick: where to go, and whether to swing.
/// `right` is the world direction that is to the right on screen. `round` is 1 or -1: which way it circles while
/// it waits its turn. `may_swing`: no other enemy has only just started a swing.
fn think(a: &mut Actor, prey: Option<V>, right: V, round: f32, may_swing: bool, dt: f32) -> (V, bool, bool) {
    let still = ([0.0, 0.0], false, false);
    let (reach, state) = (a.kind.reach, a.state);
    let Some(brain) = &mut a.brain else { return still };
    if state != State::Slash {
        brain.wait -= dt;
    }
    let Some(prey) = prey else { return still };
    let d = sub(prey, a.pos);
    let far = len(d);
    if far > brain.aggro * if brain.awake { 3.0 } else { 1.0 } {
        brain.awake = false;
        return still;
    }
    brain.awake = true;
    if !matches!(state, State::Idle | State::Run) {
        return still;
    }
    let toward = unit(d, a.facing);
    if !brain.engaged {
        // not its turn: it keeps its distance and paces round the fight, sword toward the player
        let across = [-toward[1] * round, toward[0] * round];
        let go = add(mul(toward, ((far - RING) / 12.0).clamp(-1.0, 1.0)), mul(across, 0.45));
        if far < RING + 30.0 {
            // slower than a run
            return (mul(go, 0.45 / len(go).max(0.45)), false, false);
        }
        return (unit(go, toward), false, false);
    }
    // It makes for the player's side, as the picture shows them, whichever side it is on already: two fighters one
    // above the other on screen hide each other, side by side both can be seen. If it cannot find that place within
    // half a second of being in reach, where it stands will do.
    let side = if dot(d, right) > 0.0 { -1.0 } else { 1.0 };
    let place = sub(add(prey, mul(right, side * reach * 0.7)), a.pos);
    brain.near = if far <= reach * 0.75 { brain.near + dt } else { 0.0 };
    if far > reach * 0.75 || (len(place) > 4.0 && brain.near < 0.5) {
        return (unit(place, toward), false, false);
    }
    // in place: stand, face them, and swing when rested
    a.facing = toward;
    if brain.wait <= 0.0 && may_swing {
        brain.wait = brain.rest;
        return (toward, true, false);
    }
    still
}

// -------------------------------------------------------------------------------------------------------------------
// A stand-in player, for running a scene with nobody at the keys.

/// Plays the player off-screen: walks a route, dashes now and then on the long legs, and fights whoever comes
/// near. It checks nothing; it is there so `--bench` has a game to time and pictures to save. Call `frame` in place
/// of `Game::update`.
pub struct Auto {
    route: Vec<V>,
    next: usize,
    pub frames: usize,
    /// Frames worth looking at: (frame, what happens there).
    pub marks: Vec<(usize, String)>,
    /// Frames since the route ran out.
    after: usize,
    /// The nearest it has been to the stop it is walking to, and the frames since it last got nearer.
    nearest: f32,
    stuck: usize,
    /// Frames it has been within reach of a foe without finding its place beside them.
    close: usize,
}

impl Auto {
    pub fn new(route: Vec<V>) -> Auto {
        Auto { route, next: 0, frames: 0, marks: Vec::new(), after: 0, nearest: f32::MAX, stuck: 0, close: 0 }
    }

    /// The route is walked, or the player has fallen, and a few seconds have gone by since.
    pub fn done(&self) -> bool {
        self.after > 240
    }

    pub fn frame(&mut self, game: &mut Game, scene: &mut Scene, cam_angle: f32, dt: f32) {
        let me = game.player;
        let p = &game.actors[me];
        let (pos, team) = (p.pos, p.team);
        let go = |to: V| world_to_screen(unit(sub(to, pos), [0.0, 0.0]), cam_angle);
        let mut input = Input::default();
        let foe = game.actors.iter().filter(|a| a.alive() && a.team != team).map(|a| (len(sub(a.pos, pos)), a.pos)).min_by(|a, b| a.0.total_cmp(&b.0));
        let crowd = game.actors.iter().filter(|a| a.alive() && a.team != team && len(sub(a.pos, pos)) < WHIRL.reach).count();
        // a sword held back within reach of it: the warning before an enemy's cut
        let threat = game.actors.iter().find(|a| {
            a.alive() && a.team != team && a.state == State::Slash && !a.struck && a.state_time > a.kind.hold * 0.5 && len(sub(a.pos, pos)) < a.kind.reach + a.kind.radius + 14.0
        });
        if !p.alive() {
            self.after += 1;
        } else if let Some((at, cut_in)) = threat.map(|a| (a.pos, a.kind.hold + a.kind.windup - a.state_time)) {
            if p.dash_wait > 0.0 && game.guard_wait <= 0.0 {
                // no dash to be had: turn the blow aside, at the moment it comes
                input.skills[Skill::Guard as usize] = cut_in < PARRY_SECS * 0.6;
            } else {
                // get out from under it: dash away if a dash is to be had, walk away if not
                input.mv = world_to_screen(unit(sub(pos, at), [1.0, 0.0]), cam_angle);
                input.dash = true;
            }
        } else if game.spirit >= 1.0 && crowd >= 2 {
            input.skills[Skill::Whirl as usize] = true;
        } else if let Some((_, at)) = foe.filter(|f| game.spirit >= 2.0 && f.0 > 60.0 && f.0 < 120.0) {
            input.mv = go(at);
            input.skills[Skill::Gale as usize] = true;
        } else if let Some((far, at)) = foe.filter(|f| f.0 < 80.0) {
            // close with them from the side they are on, as the picture shows it (a foe straight above or below
            // is half hidden), and keep swinging; after a second in reach, swing from wherever it stands
            let right = screen_to_world([1.0, 0.0], cam_angle);
            let side = if dot(sub(pos, at), right) < 0.0 { -1.0 } else { 1.0 };
            let place = add(at, mul(right, side * 20.0));
            let level = dot(sub(pos, at), right).abs() > 0.8 * far;
            self.close = if far < 24.0 { self.close + 1 } else { 0 };
            input.slash = far < 24.0 && (level || self.close > 60) && self.frames % 5 == 0;
            input.mv = if input.slash || len(sub(place, pos)) < 2.0 { mul(go(at), 0.05) } else { go(place) };
        } else if let Some(&to) = self.route.get(self.next) {
            let far = len(sub(to, pos));
            if far < self.nearest - 1.0 {
                (self.nearest, self.stuck) = (far, 0);
            } else {
                self.stuck += 1;
            }
            if far < 6.0 || self.stuck > 240 {
                // it walks straight at a stop and knows no way round: one it cannot reach is given up, and said so
                let what = if far < 6.0 { "reached".to_string() } else { format!("could not get nearer than {:.0} px to", self.nearest) };
                self.next += 1;
                (self.nearest, self.stuck) = (f32::MAX, 0);
                self.marks.push((self.frames, format!("{what} stop {} of the route", self.next)));
            } else {
                input.mv = go(to);
                input.dash = far > 90.0 && self.frames % 170 == 120;
            }
        } else {
            self.after += 1;
        }
        let seen = game.ticks;
        game.update(scene, &input, cam_angle, dt);
        self.frames += 1;
        for e in game.events.iter().filter(|e| e.tick > seen) {
            match e.what {
                What::Hit { by, died, .. } if by == me => self.marks.push((self.frames, if died { "the player's killing blow".to_string() } else { "the player's swing hits".to_string() })),
                What::Hit { on, .. } if on == me => self.marks.push((self.frames, format!("the player is hit: health {}", game.actors[me].health))),
                What::Dash { .. } => self.marks.push((self.frames, "the player dashes".to_string())),
                What::Whirl { .. } => self.marks.push((self.frames, "the player whirls".to_string())),
                What::Gale { .. } => self.marks.push((self.frames, "the player looses a gale".to_string())),
                What::Parry { .. } => self.marks.push((self.frames, "the player turns a blow aside".to_string())),
                _ => {}
            }
        }
    }

    /// `cut`: the run was stopped from outside (by --frames), so not having finished is nothing to remark on.
    pub fn report(&self, cut: bool) {
        for (frame, what) in &self.marks {
            println!("frame {frame}: {what}");
        }
        if !cut && self.next < self.route.len() && self.done() {
            println!("note: the stand-in player fell after {} frames with {} of {} stops reached", self.frames, self.next, self.route.len());
        } else if !self.done() && !cut {
            println!("note: the stand-in player stopped after {} frames with {} of {} stops reached", self.frames, self.next, self.route.len());
        }
    }
}

// -------------------------------------------------------------------------------------------------------------------
// The fight test's script.

/// One line of the test's report.
struct Check {
    name: &'static str,
    pass: bool,
    detail: String,
}

/// Plays the fight test: a fixed sequence of inputs, with checks of what the game did. Call `frame` in place of
/// `Game::update` until `done`, then `report`.
pub struct Script {
    dummy: usize,
    wall: usize,
    enemy: Option<usize>,
    phase: usize,
    /// Frames in this phase, and in all.
    t: usize,
    pub frames: usize,
    /// A small counter for the steps inside a phase.
    step: usize,
    checks: Vec<Check>,
    /// Frames worth looking at: (frame, what happens there).
    pub marks: Vec<(usize, String)>,
    // what the checks remember between frames
    /// `Game::ticks` before this frame's update.
    seen: u64,
    worst: f32,
    least: f32,
    from: V,
    hit_frame: usize,
    hit_time: f32,
    hit_pos: V,
    health: f32,
    particles: usize,
    held: bool,
    woke: Option<usize>,
    wound: Option<usize>,
    /// The two bandits a skill is tried on.
    pair: [usize; 2],
}

const PHASES: usize = 10;

impl Script {
    pub fn new(arena: &Arena, dummy: usize) -> Script {
        Script {
            dummy,
            wall: arena.wall,
            enemy: None,
            phase: 0,
            t: 0,
            frames: 0,
            step: 0,
            checks: Vec::new(),
            marks: Vec::new(),
            seen: 0,
            worst: 0.0,
            least: f32::MAX,
            from: [0.0, 0.0],
            hit_frame: 0,
            hit_time: 0.0,
            hit_pos: [0.0, 0.0],
            health: 0.0,
            particles: 0,
            held: true,
            woke: None,
            wound: None,
            pair: [0, 0],
        }
    }

    pub fn done(&self) -> bool {
        self.phase >= PHASES
    }

    fn check(&mut self, name: &'static str, pass: bool, detail: String) {
        self.checks.push(Check { name, pass, detail });
    }

    fn next(&mut self) {
        self.phase += 1;
        self.t = 0;
        self.step = 0;
    }

    /// One frame: decides the input, runs `Game::update` with it, and looks at what came of it.
    pub fn frame(&mut self, game: &mut Game, scene: &mut Scene, assets: &Assets, cam_angle: f32, dt: f32) {
        if self.done() {
            game.update(scene, &Input::default(), cam_angle, dt);
            return;
        }
        let me = game.player;
        let (pos, r, z) = (game.actors[me].pos, game.actors[me].kind.radius, [0.0, 30.0]);
        let foe = game.actors[self.dummy].pos;
        // the script thinks in the world; the game wants the stick as it is on screen
        let go = |to: V| world_to_screen(unit(sub(to, pos), [0.0, 0.0]), cam_angle);
        let mut input = Input::default();
        let (t, step) = (self.t, self.step);
        match self.phase {
            // run north into the wall, dash at it, then lean on it at a slant
            0 => {
                input.mv = if t < 120 { go(add(pos, [0.0, -1.0])) } else { go(add(pos, [1.0, -1.0])) };
                input.dash = t == 90;
            }
            // walk to a spot out of reach of the dummy, face it, swing
            1 | 2 => {
                let gap = if self.phase == 1 { 60.0 } else { 26.0 };
                let spot = [foe[0] - gap, foe[1]];
                match step {
                    0 if len(sub(spot, pos)) > 1.5 => input.mv = go(spot),
                    0 => self.step = 1,
                    1..=10 => self.step += 1,
                    11 | 12 => {
                        input.mv = go(add(pos, [1.0, 0.0]));
                        self.step += 1;
                    }
                    13 => {
                        input.slash = true;
                        self.step = 14;
                        self.t = 0;
                    }
                    _ => {}
                }
            }
            // go at the dummy until it is dead
            3 => {
                if len(sub(foe, pos)) > 21.0 {
                    input.mv = go(foe);
                } else if t % 4 == 0 {
                    input.slash = true;
                }
            }
            // a guard raised as the bandit of phase 4 cuts
            6 => {
                let cut_in = self.enemy.map(|i| &game.actors[i]).filter(|e| e.state == State::Slash && !e.struck).map(|e| e.kind.hold + e.kind.windup - e.state_time);
                input.skills[Skill::Guard as usize] = cut_in.is_some_and(|s| s < 0.1) && step == 0;
            }
            // a whirl between two, a gale at two in a row, and one more with nothing to pay for it
            7 => input.skills[Skill::Whirl as usize] = t == 2,
            8 => {
                input.mv = if t == 2 { go(add(pos, [1.0, 0.0])) } else { [0.0, 0.0] };
                input.skills[Skill::Gale as usize] = t == 2;
            }
            9 => input.skills[Skill::Gale as usize] = t == 2,
            // stand still and let a bandit come
            _ => {}
        }
        if matches!(self.phase, 7 | 8) && t == 0 {
            // two bandits who only stand there: either side of the player, or one behind the other
            let at = if self.phase == 7 { [[-24.0, 4.0], [24.0, -4.0]] } else { [[60.0, 0.0], [110.0, 0.0]] };
            for e in game.actors.iter_mut().filter(|a| a.team != 0) {
                (e.state, e.health) = (State::Dead, 0.0);
            }
            self.pair = at.map(|at| game.spawn(assets, scene, &BANDIT, add(pos, at), 1, None).unwrap_or(0));
            game.spirit = 1.0;
        }
        if self.phase == 6 && t == 0 {
            game.spirit = 1.0;
        }
        if self.phase == 9 && t == 0 {
            game.spirit = 0.5;
        }
        if self.phase == 4 && t == 0 {
            let at = game.world.push_out([pos[0] - 70.0, pos[1]], BANDIT.radius, z);
            self.enemy = game.spawn(assets, scene, &BANDIT, at, 1, Some(Brain::new(200.0, 1.0))).ok();
            self.health = game.actors[me].health;
            self.least = f32::MAX;
        }
        let before = (scene.effects.particles.len(), game.actors[self.dummy].health);
        self.seen = game.ticks;

        game.update(scene, &input, cam_angle, dt);
        self.frames += 1;
        self.t += 1;

        let (t, frame) = (self.t, self.frames);
        let p = &game.actors[me];
        let d = &game.actors[self.dummy];
        // what happened in this frame's ticks
        let news = || game.events.iter().filter(|e| e.tick > self.seen);
        let swung = news().any(|e| e.what == What::Swing { by: me });
        let landed = news().any(|e| matches!(e.what, What::Hit { by, .. } if by == me));
        match self.phase {
            0 => {
                let wall = game.world.colliders.iter().find(|c| c.tag == self.wall);
                let gap = wall.map_or(f32::MAX, |c| c.distance(p.pos) - r);
                self.worst = self.worst.max(game.world.depth(p.pos, r, z));
                self.least = self.least.min(gap);
                if t == 90 {
                    self.from = [gap, 0.0];
                }
                if t == 120 {
                    let dashed = game.events.iter().any(|e| e.what == What::Dash { by: me });
                    self.check(
                        "the player cannot enter a solid object",
                        wall.is_some() && self.worst < 0.01 && self.least > -0.01 && self.from[0].abs() < 0.05 && gap.abs() < 0.05 && dashed,
                        format!(
                            "ran 1.5 s at the wall, then dashed at it: {:.3} px from its face after the run, {gap:.3} px after the dash, deepest overlap with anything {:.4} px",
                            self.from[0], self.worst
                        ),
                    );
                    self.from = p.pos;
                }
                if t == 132 {
                    let along = p.pos[0] - self.from[0];
                    self.check(
                        "the player slides along what it runs into",
                        along > 8.0 && self.worst < 0.01 && gap.abs() < 0.05,
                        format!("pushed at the wall at a slant for 12 frames: went {along:.1} px along it, still {gap:.3} px from its face"),
                    );
                }
                if t == 165 {
                    self.next();
                }
            }
            1 => {
                if swung {
                    self.marks.push((frame, "the swing that is out of range cuts".to_string()));
                    self.from = [len(sub(d.pos, p.pos)), 0.0];
                }
                if step == 14 && t == 45 {
                    let far = self.from[0];
                    let swings = game.events.iter().filter(|e| e.what == What::Swing { by: me }).count();
                    self.check(
                        "a slash out of range does not hurt the enemy",
                        swings == 1 && d.health == BANDIT.health && !game.events.iter().any(|e| matches!(e.what, What::Hit { .. })),
                        format!("cut from {far:.1} px away (reach {} px + the enemy's radius {} px): the swing happened, enemy health {} of {}", SWORDSMAN.reach, BANDIT.radius, d.health, BANDIT.health),
                    );
                    self.next();
                }
            }
            2 => {
                if landed && self.hit_frame == 0 {
                    self.hit_frame = frame;
                    self.hit_time = game.time;
                    self.hit_pos = d.pos;
                    self.from = p.pos;
                    self.particles = scene.effects.particles.len().saturating_sub(before.0);
                    self.marks.push((frame, "the swing that hits the enemy cuts (hit-stop starts)".to_string()));
                    let far = len(sub(d.pos, p.pos));
                    self.check(
                        "a slash in range damages the enemy",
                        d.health == before.1 - SWORDSMAN.damage && d.state == State::Hurt && d.flash > 0.9,
                        format!("cut from {far:.1} px away: enemy health {} to {}, state {:?}, flash {:.2}", before.1, d.health, d.state, d.flash),
                    );
                    let fx = game.kinds.iter().any(|k| k.is_some());
                    self.check(
                        "a hit throws effect particles and shakes the camera",
                        (self.particles >= 15 || !fx) && scene.shake.amount > 1.0,
                        format!("{} new particles on the hit frame, shake {:.1} px", self.particles, scene.shake.amount),
                    );
                    self.held = true;
                    self.step = 20;
                } else if self.hit_frame > 0 {
                    let since = frame - self.hit_frame;
                    // 8 ticks at two ticks a frame: the three frames after the hit are wholly inside the stop
                    if since <= 3 {
                        self.held &= game.time == self.hit_time && d.pos == self.hit_pos && p.pos == self.from && game.stopped() > 0;
                    }
                    if since == 8 {
                        self.check(
                            "hit-stop pauses game time",
                            self.held && game.frozen == HIT_STOP as u64 && game.time > self.hit_time && d.pos != self.hit_pos,
                            format!(
                                "the clock and both fighters stood still for the 3 frames after the hit; {} ticks were skipped in all ({} wanted), then time ran on",
                                game.frozen, HIT_STOP
                            ),
                        );
                    }
                    if since == 45 {
                        let thrown = dot(sub(d.pos, self.hit_pos), unit(sub(self.hit_pos, self.from), [1.0, 0.0]));
                        self.check(
                            "and knocks it back",
                            thrown > 8.0 && game.world.depth(d.pos, r, z) < 0.01,
                            format!("the enemy ended {thrown:.1} px further from the player"),
                        );
                        self.next();
                    }
                }
            }
            3 => {
                if landed {
                    self.marks.push((frame, if d.alive() { "another hit".to_string() } else { "the killing blow".to_string() }));
                }
                if !d.alive() && self.step == 0 {
                    self.step = 1;
                    self.t = 0;
                } else if (self.step == 1 && t == 40) || t > 1200 {
                    let hits = game.events.iter().filter(|e| matches!(e.what, What::Hit { on, .. } if on == self.dummy)).count();
                    let died = game.events.iter().filter(|e| matches!(e.what, What::Hit { on, died: true, .. } if on == self.dummy)).count();
                    self.check(
                        "an enemy dies at zero health",
                        d.state == State::Dead && d.health == 0.0 && hits == (BANDIT.health / SWORDSMAN.damage).ceil() as usize && died == 1 && !scene.pushers.iter().any(|q| q.pos == d.pos),
                        format!("{hits} hits of {} on {} health: health {}, state {:?}", SWORDSMAN.damage, BANDIT.health, d.health, d.state),
                    );
                    self.next();
                }
            }
            4 => {
                let Some(e) = self.enemy.map(|i| &game.actors[i]) else {
                    self.check("an enemy approaches, winds up and hurts the player", false, "the bandit could not be spawned".to_string());
                    self.phase = PHASES;
                    return;
                };
                self.least = self.least.min(len(sub(e.pos, p.pos)));
                if e.state == State::Slash && self.woke.is_none() {
                    self.woke = Some(frame);
                    self.marks.push((frame, "the bandit starts its wind-up".to_string()));
                }
                if p.health < self.health && self.wound.is_none() {
                    self.wound = Some(frame);
                    self.marks.push((frame, "the bandit's swing hits the player".to_string()));
                }
                if self.wound.is_some_and(|w| frame == w + 30) || t > 600 {
                    let warned = self.woke.zip(self.wound).map_or(0.0, |(a, b)| (b - a) as f32 / 60.0);
                    self.check(
                        "an enemy approaches, winds up and hurts the player",
                        p.health == self.health - BANDIT.damage && warned >= BANDIT.hold + BANDIT.windup - 0.02,
                        format!("the bandit walked 70 px to the player, swung {warned:.2} s after it began to: player health {} to {}", self.health, p.health),
                    );
                    self.check(
                        "characters do not stand in each other",
                        self.least >= p.kind.radius + e.kind.radius - 0.5,
                        format!("nearest the two came: {:.2} px between middles (radii {} + {})", self.least, p.kind.radius, e.kind.radius),
                    );
                    self.next();
                }
            }
            5 => {
                let living = game.actors.iter().filter(|a| a.alive()).count();
                self.check(
                    "every living actor is a grass pusher",
                    scene.pushers.len() == living && scene.pushers.first().is_some_and(|q| q.pos == p.pos),
                    format!("{} pushers for {living} living actors, the first at the player", scene.pushers.len()),
                );
                self.health = p.health;
                self.from = [1.0, 0.0];
                self.next();
            }
            6 => {
                let turned = news().find_map(|e| if let What::Parry { on, .. } = e.what { Some(on) } else { None });
                if let (0, Some(on)) = (step, turned) {
                    let e = &game.actors[on];
                    self.marks.push((frame, "the guard turns the blow aside".to_string()));
                    self.check(
                        "a guard raised in time turns a blow aside",
                        p.health == self.health && e.state == State::Hurt && e.stun == STUN_SECS && game.spirit > self.from[0] + 0.5,
                        format!("player health still {}, the bandit is {:?} for {:.1} s more, spirit {:.2} to {:.2}", p.health, e.state, HURT_SECS + e.stun, self.from[0], game.spirit),
                    );
                    self.step = 1;
                    self.t = 0;
                } else if step == 1 && t == 60 {
                    let e = self.enemy.map(|i| &game.actors[i]);
                    self.check(
                        "and leaves its owner stunned",
                        e.is_some_and(|e| e.state == State::Hurt) && p.health == self.health,
                        format!("a second later the bandit is {:?}", e.map(|e| e.state)),
                    );
                    self.next();
                } else if step == 0 && t > 400 {
                    self.check("a guard raised in time turns a blow aside", false, "no blow was turned aside in 400 frames".to_string());
                    self.next();
                }
            }
            7 | 8 if t == 80 => {
                let hits = self.pair.map(|e| game.events.iter().filter(|h| matches!(h.what, What::Hit { by, on, .. } if by == me && on == e)).count());
                let left = self.pair.map(|e| game.actors[e].health);
                let (name, want, blow) = if self.phase == 7 { ("a whirl cuts on both sides", 2, WHIRL) } else { ("a gale passes through everyone in its way, hitting each once", 1, GALE) };
                self.check(
                    name,
                    (0..2).all(|k| hits[k] == want && left[k] == BANDIT.health - blow.damage * hits[k] as f32) && game.spirit < 0.2,
                    format!("hits {hits:?}, health left {left:?} of {}, spirit 1 to {:.2}", BANDIT.health, game.spirit),
                );
                self.next();
            }
            9 if t == 10 => {
                let refused = game.events.iter().any(|e| matches!(e.what, What::Refused { .. }));
                self.check("a gale needs spirit", refused && game.gales.is_empty() && p.state == State::Idle, format!("asked for one with {:.2} spirit: refused {refused}", game.spirit));
                self.next();
            }
            _ => {}
        }
    }

    /// Prints a PASS or FAIL line for every check. True when all passed and the script ran to its end, or was cut
    /// short from outside (`cut`: by --frames, to save a picture of the middle of it) with no check failed so far.
    pub fn report(&self, cut: bool) -> bool {
        for (frame, what) in &self.marks {
            println!("frame {frame}: {what}");
        }
        for c in &self.checks {
            println!("{}  {}: {}", if c.pass { "PASS" } else { "FAIL" }, c.name, c.detail);
        }
        if !self.done() && cut {
            println!("note: stopped by --frames after {} frames, in phase {} of {PHASES}: the later checks were not run", self.frames, self.phase + 1);
        } else if !self.done() {
            println!("FAIL  the script did not finish: stopped in phase {} of {PHASES} after {} frames", self.phase + 1, self.frames);
        }
        (self.done() || cut) && self.checks.iter().all(|c| c.pass)
    }
}
