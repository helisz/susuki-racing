//! Sector Zero: a twin-stick fight in a dark lab.
//!
//! The marine has a flashlight, four guns and a dash. Aliens come out of the floor vents in three waves: runners,
//! spitters, kamikaze spores, armoured brutes and nests that keep hatching runners. Every kill leaves green blood
//! on the tile floor (stamped into the ground's tile map, not kept as an entity), drops coins and sometimes a
//! medkit, ammo or armour, and throws shells on the floor.
//!
//! `Game::update` steps the fight at a fixed 120 Hz whatever the frame rate. Nothing here draws: `sync` writes the
//! fight into the `Scene` (flat sprites, lights, temporary flashes) and `Auto` is the stand-in marine that plays
//! the whole game under `--bench`.

use crate::lab;
use std::f32::consts::TAU;
use susuki::assets::Assets;
use susuki::collide::World;
use susuki::effects::Burst;
use susuki::scene::{facing, Light, Scene, Sprite};
use susuki::tiles::Tile;

type V = [f32; 2];

/// Seconds in one step of the game.
pub const TICK: f32 = 1.0 / 120.0;

// ---------------------------------------------------------------- tuning
const PLAYER_SPEED: f32 = 112.0;
const PLAYER_RADIUS: f32 = 7.0;
pub const DASH_SPEED: f32 = 560.0;
pub const DASH_TIME: f32 = 0.16;
pub const DASH_CD: f32 = 0.68;
const DASH_BUFFER: f32 = 0.14;
pub const PLAYER_MAX_HP: f32 = 100.0;
pub const PLAYER_MAX_ARMOR: f32 = 60.0;
pub const START_ARMOR: f32 = 40.0;
const HURT_IFRAMES: f32 = 0.45;
const PICKUP_MAGNET: f32 = 48.0;
const PICKUP_TAKE: f32 = 16.0;
const MAX_ENEMIES: usize = 30;
const MAX_PICKUPS: usize = 64;
const MAX_SHELLS: usize = 90;
const SPAWN_SECS: f32 = 0.35;
pub const WAVES: usize = 3;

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
    if l > 1e-4 {
        mul(a, 1.0 / l)
    } else {
        or
    }
}
fn clamp_len(a: V) -> V {
    let l = len(a);
    if l > 1.0 {
        mul(a, 1.0 / l)
    } else {
        a
    }
}
fn dist(a: V, b: V) -> f32 {
    len(sub(a, b))
}

/// A small deterministic random source (xorshift64*), so a run is the same on every machine.
struct Rand(u64);
impl Rand {
    fn new(seed: u64) -> Rand {
        Rand(seed | 1)
    }
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x >> 16) as u32
    }
    fn f(&mut self) -> f32 {
        self.next() as f32 / 4_294_967_296.0
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
    fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            0
        } else {
            self.next() % n
        }
    }
}

// ---------------------------------------------------------------- weapons
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WeaponKind {
    Pistol,
    Shotgun,
    Rifle,
    Rocket,
}

pub const WEAPON_COUNT: usize = 4;

#[derive(Clone, Copy)]
pub struct Weapon {
    pub kind: WeaponKind,
    pub short: &'static str,
    /// Seconds between two trigger pulls.
    pub interval: f32,
    pub pellets: usize,
    pub damage: f32,
    pub speed: f32,
    pub life: f32,
    pub spread: f32,
    pub knock: f32,
    /// Radius of the explosion, 0 for no explosion.
    pub blast: f32,
    /// 0: infinite (the pistols).
    pub ammo_max: u32,
    pub start_ammo: u32,
    pub wave_ammo: u32,
    pub shake: f32,
    pub scale: f32,
}

pub const WEAPONS: [Weapon; WEAPON_COUNT] = [
    Weapon { kind: WeaponKind::Pistol, short: "PISTOLS", interval: 0.145, pellets: 1, damage: 15.0, speed: 580.0, life: 0.95, spread: 0.02, knock: 70.0, blast: 0.0, ammo_max: 0, start_ammo: 0, wave_ammo: 0, shake: 0.35, scale: 1.0 },
    Weapon { kind: WeaponKind::Shotgun, short: "SHOTGUN", interval: 0.62, pellets: 7, damage: 10.0, speed: 500.0, life: 0.30, spread: 0.30, knock: 115.0, blast: 0.0, ammo_max: 40, start_ammo: 24, wave_ammo: 10, shake: 1.9, scale: 0.8 },
    Weapon { kind: WeaponKind::Rifle, short: "RIFLE", interval: 0.075, pellets: 1, damage: 13.0, speed: 680.0, life: 0.85, spread: 0.05, knock: 42.0, blast: 0.0, ammo_max: 240, start_ammo: 120, wave_ammo: 60, shake: 0.4, scale: 0.9 },
    Weapon { kind: WeaponKind::Rocket, short: "ROCKETS", interval: 0.85, pellets: 1, damage: 45.0, speed: 310.0, life: 1.7, spread: 0.012, knock: 200.0, blast: 84.0, ammo_max: 12, start_ammo: 5, wave_ammo: 2, shake: 1.4, scale: 1.0 },
];

// ---------------------------------------------------------------- aliens
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Foe {
    Runner = 0,
    Spitter = 1,
    Brute = 2,
    Kamikaze = 3,
    Spawner = 4,
}

#[derive(Clone, Copy)]
pub struct FoeSpec {
    pub hp: f32,
    pub speed: f32,
    pub radius: f32,
    /// How much a knockback pushes it: a brute barely moves.
    pub mass: f32,
    pub damage: f32,
    pub contact_cd: f32,
    pub coins: u32,
    pub big: bool,
    /// Kamikaze blast, and what a barrel or a dying kamikaze does.
    pub blast: f32,
}

impl Foe {
    pub fn spec(self) -> FoeSpec {
        match self {
            Foe::Runner => FoeSpec { hp: 26.0, speed: 94.0, radius: 7.0, mass: 1.0, damage: 8.0, contact_cd: 0.75, coins: 1, big: false, blast: 0.0 },
            Foe::Spitter => FoeSpec { hp: 42.0, speed: 50.0, radius: 8.0, mass: 1.1, damage: 5.0, contact_cd: 0.9, coins: 1, big: false, blast: 0.0 },
            Foe::Brute => FoeSpec { hp: 230.0, speed: 35.0, radius: 14.0, mass: 5.0, damage: 20.0, contact_cd: 1.0, coins: 4, big: true, blast: 0.0 },
            Foe::Kamikaze => FoeSpec { hp: 22.0, speed: 158.0, radius: 6.5, mass: 0.8, damage: 0.0, contact_cd: 0.5, coins: 1, big: false, blast: 46.0 },
            Foe::Spawner => FoeSpec { hp: 155.0, speed: 0.0, radius: 15.0, mass: 12.0, damage: 0.0, contact_cd: 0.5, coins: 5, big: true, blast: 0.0 },
        }
    }
    pub fn sheet_id(self) -> &'static str {
        match self {
            Foe::Runner => "sz-runner",
            Foe::Spitter => "sz-spitter",
            Foe::Brute => "sz-brute",
            Foe::Kamikaze => "sz-kamikaze",
            Foe::Spawner => "sz-spawner",
        }
    }
    pub fn anim_name(self) -> &'static str {
        match self {
            Foe::Spawner => "idle",
            _ => "walk",
        }
    }
    pub fn all() -> [Foe; 5] {
        [Foe::Runner, Foe::Spitter, Foe::Brute, Foe::Kamikaze, Foe::Spawner]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PropKind {
    Crate,
    Barrel,
}

#[derive(Clone, Copy)]
struct Prop {
    kind: PropKind,
    pos: V,
    radius: f32,
    hp: f32,
    flash: f32,
    alive: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PickKind {
    Coin,
    Medkit,
    Ammo,
    Armor,
}

#[derive(Clone, Copy)]
struct Pickup {
    kind: PickKind,
    pos: V,
    age: f32,
    value: u32,
}

#[derive(Clone, Copy)]
pub struct Enemy {
    pub kind: Foe,
    pub pos: V,
    pub vel: V,
    pub facing: V,
    pub hp: f32,
    pub max_hp: f32,
    pub flash: f32,
    pub anim_t: f32,
    /// Ranged (spitter / spawner) cooldown, and the melee touch cooldown.
    pub cd: f32,
    pub touch_cd: f32,
    /// Kamikaze: time to detonation once lit.
    pub fuse: f32,
    pub spawn_t: f32,
    pub strafe: f32,
    pub hurt_show: f32,
    pub speed: f32,
    pub alive: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ShotKind {
    Bullet,
    Rocket,
}

#[derive(Clone, Copy)]
struct Shot {
    pos: V,
    vel: V,
    life: f32,
    damage: f32,
    knock: f32,
    radius: f32,
    scale: f32,
    kind: ShotKind,
    blast: f32,
    alive: bool,
}

#[derive(Clone, Copy)]
struct Acid {
    pos: V,
    vel: V,
    life: f32,
    damage: f32,
    radius: f32,
    alive: bool,
}

#[derive(Clone, Copy)]
struct Shell {
    pos: V,
    angle: f32,
}

#[derive(Clone, Copy)]
struct Flash {
    pos: V,
    colour: [f32; 3],
    radius: f32,
    strength: f32,
    left: f32,
    life: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Decal {
    /// Green alien blood.
    Ichor,
    /// Red human blood.
    Blood,
    Acid,
    Scorch,
}

#[derive(Clone, Copy)]
struct Spawn {
    at: f32,
    kind: Foe,
    pos: V,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Fighting,
    Intermission,
}

// ---------------------------------------------------------------- what happened (for the sound)
#[derive(Clone, Copy, Debug)]
pub enum What {
    Shoot(WeaponKind, V),
    Empty(V),
    Hit(V),
    Kill(V, Foe),
    Hurt(V),
    Down(V),
    Explode(V),
    Pickup(PickKind, V),
    Wave(usize),
    Cleared,
    Dash(V),
    Switch(WeaponKind),
    Break(V),
    Acid(V),
}

#[derive(Clone, Copy, Debug)]
pub struct Event {
    pub tick: u64,
    pub what: What,
}

// ---------------------------------------------------------------- the marine
pub struct Player {
    pub pos: V,
    pub vel: V,
    pub aim: V,
    pub hp: f32,
    pub armor: f32,
    pub alive: bool,
    pub weapon: usize,
    pub ammo: [u32; WEAPON_COUNT],
    pub fire_cd: f32,
    pub dash_time: f32,
    pub dash_cd: f32,
    pub dash_dir: V,
    pub hurt_cd: f32,
    pub flash: f32,
    pub walk_t: f32,
    pub moving: bool,
    pub coins: u32,
    pub kills: u32,
    pub muzzle_t: f32,
    pub pistol_side: bool,
}

impl Player {
    fn new(at: V) -> Player {
        let mut ammo = [0u32; WEAPON_COUNT];
        for (n, w) in WEAPONS.iter().enumerate() {
            ammo[n] = w.start_ammo;
        }
        Player {
            pos: at,
            vel: [0.0, 0.0],
            aim: [0.0, -1.0],
            hp: PLAYER_MAX_HP,
            armor: START_ARMOR,
            alive: true,
            weapon: 0,
            ammo,
            fire_cd: 0.0,
            dash_time: 0.0,
            dash_cd: 0.0,
            dash_dir: [1.0, 0.0],
            hurt_cd: 0.0,
            flash: 0.0,
            walk_t: 0.0,
            moving: false,
            coins: 0,
            kills: 0,
            muzzle_t: 0.0,
            pistol_side: false,
        }
    }
}

/// What the player wants this frame. `mv` and `aim` are world directions; edges (`dash`, `switch`, `flashlight`)
/// are taken once per frame by `Game::update`.
#[derive(Clone, Copy, Default)]
pub struct Input {
    pub mv: V,
    pub aim: V,
    pub fire: bool,
    pub dash: bool,
    /// -1: previous weapon (Q), 1: next weapon (E), 0: no switch.
    pub switch: i32,
    /// Toggle the flashlight (F / right mouse button).
    pub flashlight: bool,
}

// ---------------------------------------------------------------- sprite sheets
struct Sheets {
    player: usize,
    player_idle: usize,
    player_run: usize,
    walk: [usize; 5],
    foe: [usize; 5],
    bullet: usize,
    rocket: usize,
    acid: usize,
    muzzle: usize,
    ichor: usize,
    glow: usize,
    shell: usize,
    coin: usize,
    medkit: usize,
    ammo: usize,
    armor: usize,
    crate_sheet: usize,
    barrel: usize,
    spark: usize,
    hit: usize,
    blood: usize,
    dust: usize,
}

impl Sheets {
    fn new(assets: &Assets) -> Result<Sheets, String> {
        let find = |id: &str| assets.sprites.sheet(id).ok_or_else(|| format!("Sector Zero needs the sprite sheet {id}: run node examples/sectorzero/tools/make-art.js"));
        let anim_of = |sheet: usize, name: &str| -> usize { assets.sprites.sheets[sheet].anim(name).unwrap_or(0) };
        let player = find("sz-player")?;
        let mut foe = [0usize; 5];
        let mut walk = [0usize; 5];
        for k in Foe::all() {
            let sheet = find(k.sheet_id())?;
            foe[k as usize] = sheet;
            walk[k as usize] = anim_of(sheet, k.anim_name());
        }
        Ok(Sheets {
            player,
            player_idle: anim_of(player, "idle"),
            player_run: anim_of(player, "run"),
            walk,
            foe,
            bullet: find("sz-bullet")?,
            rocket: find("sz-rocket")?,
            acid: find("sz-acid")?,
            muzzle: find("sz-muzzle")?,
            ichor: find("sz-ichor")?,
            glow: find("sz-glow")?,
            shell: find("sz-shell")?,
            coin: find("sz-coin")?,
            medkit: find("sz-medkit")?,
            ammo: find("sz-ammo")?,
            armor: find("sz-armor")?,
            crate_sheet: find("sz-crate")?,
            barrel: find("sz-barrel")?,
            spark: find("spark")?,
            hit: find("hit")?,
            blood: find("blood")?,
            dust: find("dust")?,
        })
    }
}

// ---------------------------------------------------------------- the game
pub struct Game {
    pub player: Player,
    pub aim: V,
    pub enemies: Vec<Enemy>,
    shots: Vec<Shot>,
    acids: Vec<Acid>,
    pickups: Vec<Pickup>,
    props: Vec<Prop>,
    shells: Vec<Shell>,
    flashes: Vec<Flash>,
    world: World,
    pub time: f32,
    pub ticks: u64,
    owed: f32,
    pub wave: usize,
    wave_t: f32,
    next_spawn: usize,
    intermission: f32,
    phase: Phase,
    plans: Vec<Vec<Spawn>>,
    pub won: bool,
    pub lost: bool,
    pub over_t: f32,
    pub shots_fired: u32,
    pub hits_landed: u32,
    pub pickups_taken: u32,
    pub flashlight_on: bool,
    dash_buf: f32,
    pub hurt_flash: f32,
    pub recoil: f32,
    pub message: Option<(String, f32)>,
    rng: Rand,
    pub events: Vec<Event>,
    sheets: Sheets,
}

fn wave_plan(wave: usize) -> Vec<Spawn> {
    let v = lab::VENTS;
    let n = lab::NESTS;
    let list: Vec<(f32, Foe, V)> = match wave {
        0 => vec![
            (0.0, Foe::Runner, v[0]),
            (0.25, Foe::Runner, v[1]),
            (0.5, Foe::Runner, v[2]),
            (0.75, Foe::Runner, v[3]),
            (1.3, Foe::Spitter, v[0]),
            (1.6, Foe::Runner, v[1]),
            (1.9, Foe::Runner, v[2]),
            (2.2, Foe::Runner, v[3]),
            (2.9, Foe::Runner, v[0]),
            (3.2, Foe::Runner, v[1]),
            (3.7, Foe::Spitter, v[2]),
        ],
        1 => vec![
            (0.0, Foe::Spawner, n[0]),
            (0.3, Foe::Runner, v[1]),
            (0.6, Foe::Runner, v[2]),
            (0.9, Foe::Runner, v[3]),
            (1.4, Foe::Spitter, v[0]),
            (1.7, Foe::Kamikaze, v[3]),
            (2.2, Foe::Runner, v[1]),
            (2.5, Foe::Runner, v[2]),
            (3.0, Foe::Spitter, v[3]),
            (3.4, Foe::Kamikaze, v[0]),
            (3.8, Foe::Runner, v[1]),
            (4.2, Foe::Runner, v[2]),
        ],
        _ => vec![
            (0.0, Foe::Brute, v[0]),
            (0.3, Foe::Spawner, n[1]),
            (0.6, Foe::Runner, v[1]),
            (0.9, Foe::Runner, v[2]),
            (1.2, Foe::Runner, v[3]),
            (1.6, Foe::Kamikaze, v[2]),
            (2.0, Foe::Spitter, v[0]),
            (2.4, Foe::Brute, v[3]),
            (2.8, Foe::Runner, v[1]),
            (3.2, Foe::Runner, v[2]),
            (3.6, Foe::Kamikaze, v[1]),
            (4.0, Foe::Spitter, v[3]),
            (4.4, Foe::Runner, v[0]),
            (4.8, Foe::Runner, v[2]),
        ],
    };
    list.into_iter().map(|(at, kind, pos)| Spawn { at, kind, pos }).collect()
}

impl Game {
    pub fn new(assets: &Assets, scene: &mut Scene) -> Result<Game, String> {
        let sheets = Sheets::new(assets)?;
        let mut props = Vec::new();
        for pos in lab::CRATES {
            props.push(Prop { kind: PropKind::Crate, pos, radius: 10.0, hp: 34.0, flash: 0.0, alive: true });
        }
        for pos in lab::BARRELS {
            props.push(Prop { kind: PropKind::Barrel, pos, radius: 8.5, hp: 22.0, flash: 0.0, alive: true });
        }
        let mut game = Game {
            player: Player::new(lab::PLAYER_START),
            aim: [0.0, -1.0],
            enemies: Vec::new(),
            shots: Vec::new(),
            acids: Vec::new(),
            pickups: Vec::new(),
            props,
            shells: Vec::new(),
            flashes: Vec::new(),
            world: lab::world(),
            time: 0.0,
            ticks: 0,
            owed: 0.0,
            wave: 0,
            wave_t: 0.0,
            next_spawn: 0,
            intermission: 0.0,
            phase: Phase::Fighting,
            plans: (0..WAVES).map(wave_plan).collect(),
            won: false,
            lost: false,
            over_t: 0.0,
            shots_fired: 0,
            hits_landed: 0,
            pickups_taken: 0,
            flashlight_on: true,
            dash_buf: 0.0,
            hurt_flash: 0.0,
            recoil: 0.0,
            message: None,
            rng: Rand::new(0x5EC7_0A21),
            events: Vec::new(),
            sheets,
        };
        game.begin_wave(0);
        game.sync(scene);
        Ok(game)
    }

    pub fn focus(&self) -> V {
        add(self.player.pos, mul(self.aim, 12.0))
    }

    /// What the fight holds right now, for `--bench`'s report.
    pub fn stats_line(&self) -> String {
        format!(
            "{} enemies ({} alive), {} shots in flight, {} acid, {} pickups, {} shells, {} flashes",
            self.enemies.len(),
            self.enemies.iter().filter(|e| e.alive).count(),
            self.shots.len(),
            self.acids.len(),
            self.pickups.len(),
            self.shells.len(),
            self.flashes.len()
        )
    }

    /// Points the marine's flashlight and guns at a place in the world (the mouse pointer).
    pub fn aim_at(&mut self, world: V) {
        if !self.player.alive {
            return;
        }
        let d = sub(world, self.player.pos);
        if len(d) > 6.0 {
            self.aim = unit(d, self.aim);
            self.player.aim = self.aim;
        }
    }

    fn note(&mut self, what: What) {
        self.events.push(Event { tick: self.ticks, what });
        if self.events.len() > 1024 {
            self.events.drain(..512);
        }
    }

    fn begin_wave(&mut self, wave: usize) {
        self.wave = wave;
        self.wave_t = 0.0;
        self.next_spawn = 0;
        self.phase = Phase::Fighting;
        self.message = Some((format!("WAVE {} / {}", wave + 1, WAVES), 2.6));
        self.note(What::Wave(wave));
    }

    /// Steps the fight by one frame, as many fixed ticks as `dt` owes.
    pub fn update(&mut self, scene: &mut Scene, _assets: &Assets, input: &Input, dt: f32) {
        if input.switch != 0 && self.player.alive && !self.won && !self.lost {
            self.cycle_weapon(input.switch);
        }
        if input.flashlight && self.player.alive {
            self.flashlight_on = !self.flashlight_on;
        }
        if input.dash {
            self.dash_buf = DASH_BUFFER;
        }
        self.owed = (self.owed + dt.clamp(0.0, 0.1)).min(0.25);
        while self.owed >= TICK {
            self.owed -= TICK;
            self.step(scene, input);
        }
        self.sync(scene);
    }

    fn cycle_weapon(&mut self, dir: i32) {
        let n = WEAPON_COUNT as i32;
        let mut w = self.player.weapon as i32;
        for _ in 0..WEAPON_COUNT {
            w = ((w + dir) % n + n) % n;
            if WEAPONS[w as usize].ammo_max == 0 || self.player.ammo[w as usize] > 0 {
                break;
            }
        }
        self.player.weapon = w as usize;
        self.player.fire_cd = self.player.fire_cd.max(0.12);
        self.note(What::Switch(WEAPONS[w as usize].kind));
    }

    fn step(&mut self, scene: &mut Scene, input: &Input) {
        self.ticks += 1;
        self.time += TICK;
        self.recoil = (self.recoil - TICK * 7.0).max(0.0);
        self.hurt_flash = (self.hurt_flash - TICK * 2.4).max(0.0);
        if let Some((_, t)) = &mut self.message {
            *t -= TICK;
            if *t <= 0.0 {
                self.message = None;
            }
        }
        for f in &mut self.flashes {
            f.left -= TICK;
        }
        self.flashes.retain(|f| f.left > 0.0);
        for p in &mut self.props {
            p.flash = (p.flash - TICK * 8.0).max(0.0);
        }
        self.player.fire_cd = (self.player.fire_cd - TICK).max(0.0);
        self.player.dash_cd = (self.player.dash_cd - TICK).max(0.0);
        self.player.hurt_cd = (self.player.hurt_cd - TICK).max(0.0);
        self.player.flash = (self.player.flash - TICK * 6.0).max(0.0);
        self.player.muzzle_t = (self.player.muzzle_t - TICK).max(0.0);
        self.dash_buf = (self.dash_buf - TICK).max(0.0);

        if self.won || self.lost {
            self.over_t += TICK;
            return;
        }

        self.step_player(scene, input);
        self.step_shots(scene);
        self.step_acids(scene);
        self.step_pickups();
        self.step_enemies(scene);

        // waves
        match self.phase {
            Phase::Fighting => {
                self.wave_t += TICK;
                let wave = self.wave.min(WAVES - 1);
                while self.next_spawn < self.plans[wave].len() && self.wave_t >= self.plans[wave][self.next_spawn].at && self.enemies.len() < MAX_ENEMIES {
                    let sp = self.plans[wave][self.next_spawn];
                    self.next_spawn += 1;
                    self.spawn_enemy(scene, sp.kind, sp.pos);
                }
                if self.next_spawn >= self.plans[wave].len() && self.enemies.is_empty() && self.player.alive {
                    if self.wave + 1 >= WAVES {
                        self.won = true;
                        self.over_t = 0.0;
                        self.message = Some(("SECTOR CLEARED".to_string(), 5.0));
                        self.note(What::Cleared);
                    } else {
                        self.intermission = 2.6;
                        self.phase = Phase::Intermission;
                        self.message = Some((format!("WAVE {} CLEARED // RESUPPLY", self.wave + 1), 2.4));
                        for (n, w) in WEAPONS.iter().enumerate() {
                            if w.ammo_max > 0 {
                                self.player.ammo[n] = (self.player.ammo[n] + w.wave_ammo).min(w.ammo_max);
                            }
                        }
                        self.note(What::Pickup(PickKind::Ammo, self.player.pos));
                    }
                }
            }
            Phase::Intermission => {
                self.intermission -= TICK;
                if self.intermission <= 0.0 {
                    self.begin_wave(self.wave + 1);
                }
            }
        }
    }

    // ------------------------------------------------------------ player
    fn step_player(&mut self, scene: &mut Scene, input: &Input) {
        let alive = self.player.alive;
        if !alive {
            return;
        }
        let aim = unit(input.aim, self.aim);
        self.aim = aim;
        self.player.aim = aim;
        let mv = clamp_len(input.mv);
        self.player.moving = len(mv) > 0.05;

        // dash
        if self.dash_buf > 0.0 && self.player.dash_cd <= 0.0 && self.player.dash_time <= 0.0 {
            self.player.dash_dir = if len(mv) > 0.3 { unit(mv, aim) } else { aim };
            self.player.dash_time = DASH_TIME;
            self.player.dash_cd = DASH_CD;
            self.player.hurt_cd = self.player.hurt_cd.max(0.08);
            self.dash_buf = 0.0;
            self.player.flash = 0.7;
            self.note(What::Dash(self.player.pos));
        }
        let movev = if self.player.dash_time > 0.0 {
            self.player.dash_time = (self.player.dash_time - TICK).max(0.0);
            mul(self.player.dash_dir, DASH_SPEED)
        } else {
            mul(mv, PLAYER_SPEED)
        };
        let ppos = self.player.pos;
        let vel = self.player.vel;
        let moved = self.world.move_circle(ppos, mul(add(movev, vel), TICK), PLAYER_RADIUS, [0.0, 26.0]);
        let mut pos = self.push_out_props(moved.pos, PLAYER_RADIUS);
        // never stand inside an alien
        for e in &self.enemies {
            if e.alive && e.spawn_t <= 0.0 {
                let r = e.kind.spec().radius;
                let d = sub(pos, e.pos);
                let l = len(d);
                if l < r + PLAYER_RADIUS && l > 1e-3 {
                    pos = add(e.pos, mul(d, (r + PLAYER_RADIUS) / l));
                }
            }
        }
        self.player.pos = pos;
        self.player.vel = mul(self.player.vel, (-7.5 * TICK).exp());
        if self.player.moving || self.player.dash_time > 0.0 {
            self.player.walk_t += TICK;
        }

        // fire
        if input.fire && self.player.fire_cd <= 0.0 {
            let widx = self.player.weapon;
            let w = WEAPONS[widx];
            if w.ammo_max == 0 || self.player.ammo[widx] > 0 {
                self.player.fire_cd = w.interval;
                if w.ammo_max > 0 {
                    self.player.ammo[widx] -= 1;
                }
                self.fire_weapon(scene, w, aim);
            } else {
                self.player.fire_cd = 0.22;
                self.player.weapon = 0;
                self.note(What::Empty(self.player.pos));
            }
        }
    }

    fn fire_weapon(&mut self, scene: &mut Scene, w: Weapon, aim: V) {
        let ppos = self.player.pos;
        let perp = [-aim[1], aim[0]];
        let side = if self.player.pistol_side { -1.0 } else { 1.0 };
        let lateral = if w.kind == WeaponKind::Pistol { side * 3.0 } else { 0.0 };
        let muzzle = add(add(ppos, mul(aim, 12.0)), mul(perp, lateral));
        let base_angle = aim[1].atan2(aim[0]);
        for k in 0..w.pellets {
            let spread = if w.pellets > 1 {
                (k as f32 / (w.pellets - 1) as f32 - 0.5) * 2.0 * w.spread + self.rng.range(-0.035, 0.035)
            } else {
                self.rng.range(-w.spread, w.spread)
            };
            let a = base_angle + spread;
            let speed = w.speed * (1.0 + self.rng.range(-0.05, 0.05));
            let kind = if w.kind == WeaponKind::Rocket { ShotKind::Rocket } else { ShotKind::Bullet };
            self.shots.push(Shot {
                pos: add(ppos, mul(aim, 8.0)),
                vel: [a.cos() * speed, a.sin() * speed],
                life: w.life,
                damage: w.damage,
                knock: w.knock,
                radius: if kind == ShotKind::Rocket { 3.0 } else { 1.5 },
                scale: w.scale,
                kind,
                blast: w.blast,
                alive: true,
            });
        }
        if w.kind == WeaponKind::Pistol {
            self.player.pistol_side = !self.player.pistol_side;
        }
        self.shots_fired += 1;
        self.player.muzzle_t = 0.06;
        self.recoil = (self.recoil + if w.pellets > 1 { 1.2 } else { 0.5 }).min(1.6);
        scene.shake.kick(w.shake);
        self.flashes.push(Flash { pos: add(ppos, mul(aim, 16.0)), colour: [1.0, 0.78, 0.4], radius: 110.0, strength: 0.85, left: 0.07, life: 0.07 });

        let flash_shape = Burst { dir: aim, cone: 0.3, speed: [0.0, 30.0], up: [0.0, 10.0], gravity: 0.0, drag: 3.0, life: [0.05, 0.08], size: [if w.pellets > 1 { 1.3 } else { 1.0 }, 0.75], angle: base_angle, angle_spread: 0.3, fade: 0.25, ..Burst::default() };
        scene.effects.burst_with(self.sheets.muzzle, muzzle, 14.0, 1, &flash_shape);
        if w.kind != WeaponKind::Shotgun {
            let sparks = Burst { dir: aim, cone: 0.45, speed: [40.0, 170.0], up: [10.0, 60.0], gravity: 120.0, drag: 2.0, life: [0.08, 0.18], fade: 0.5, ..Burst::default() };
            scene.effects.burst_with(self.sheets.spark, muzzle, 14.0, 2, &sparks);
        }
        if w.kind != WeaponKind::Rocket {
            self.shells.push(Shell { pos: add(add(ppos, mul(aim, 2.0)), mul(perp, -side * 4.0)), angle: self.rng.range(0.0, TAU) });
            if self.shells.len() > MAX_SHELLS {
                self.shells.remove(0);
            }
        }
        self.note(What::Shoot(w.kind, muzzle));
    }

    fn hurt_player(&mut self, scene: &mut Scene, amount: f32, dir: V, knock: f32) {
        if !self.player.alive || self.player.dash_time > 0.0 || self.player.hurt_cd > 0.0 {
            return;
        }
        let (pos, dead) = {
            let p = &mut self.player;
            let absorbed = p.armor.min(amount * 0.65);
            p.armor -= absorbed;
            p.hp = (p.hp - (amount - absorbed)).max(0.0);
            p.hurt_cd = HURT_IFRAMES;
            p.flash = 0.9;
            p.vel = add(p.vel, mul(dir, knock));
            (p.pos, p.hp <= 0.0)
        };
        self.hurt_flash = 1.0;
        scene.shake.kick(3.4);
        scene.effects.burst(self.sheets.blood, pos, 12.0, 5);
        scene.effects.burst(self.sheets.spark, pos, 12.0, 2);
        let variant = self.rng.below(4);
        let off = [self.rng.range(-6.0, 6.0), self.rng.range(-4.0, 4.0)];
        self.stamp(scene, add(pos, off), Decal::Blood, variant);
        if dead {
            self.player.alive = false;
            self.lost = true;
            self.over_t = 0.0;
            self.note(What::Down(pos));
        } else {
            self.note(What::Hurt(pos));
        }
    }

    // ------------------------------------------------------------ shots and acid
    fn step_shots(&mut self, scene: &mut Scene) {
        let mut shots = std::mem::take(&mut self.shots);
        for shot in &mut shots {
            if !shot.alive {
                continue;
            }
            shot.life -= TICK;
            shot.pos = add(shot.pos, mul(shot.vel, TICK));
            if shot.life <= 0.0 {
                if shot.kind == ShotKind::Rocket {
                    self.explode(scene, shot.pos, shot.blast, 78.0, 0.0);
                }
                shot.alive = false;
                continue;
            }
            let dir = unit(shot.vel, [1.0, 0.0]);
            // walls
            if self.world.depth(shot.pos, shot.radius, [6.0, 24.0]) > 0.0 {
                if shot.kind == ShotKind::Rocket {
                    self.explode(scene, shot.pos, shot.blast, 78.0, 0.0);
                } else {
                    scene.effects.burst(self.sheets.spark, shot.pos, 10.0, 2);
                }
                shot.alive = false;
                continue;
            }
            // props
            let mut hit_prop: Option<usize> = None;
            for (i, p) in self.props.iter().enumerate() {
                if p.alive && dist(shot.pos, p.pos) <= p.radius + shot.radius {
                    hit_prop = Some(i);
                    break;
                }
            }
            if let Some(i) = hit_prop {
                if shot.kind == ShotKind::Rocket {
                    self.explode(scene, shot.pos, shot.blast, 78.0, 0.0);
                } else {
                    self.damage_prop(scene, i, shot.damage);
                }
                shot.alive = false;
                continue;
            }
            // enemies
            let mut hit_enemy: Option<usize> = None;
            for (i, e) in self.enemies.iter().enumerate() {
                if e.alive && dist(shot.pos, e.pos) <= e.kind.spec().radius + shot.radius {
                    hit_enemy = Some(i);
                    break;
                }
            }
            if let Some(i) = hit_enemy {
                if shot.kind == ShotKind::Rocket {
                    self.hurt_enemy(scene, i, shot.damage, dir, shot.knock);
                    self.hits_landed += 1;
                    self.explode(scene, shot.pos, shot.blast, 78.0, 0.0);
                } else {
                    self.hurt_enemy(scene, i, shot.damage, dir, shot.knock);
                    self.hits_landed += 1;
                    scene.effects.burst(self.sheets.spark, shot.pos, 10.0, 2);
                }
                shot.alive = false;
            }
        }
        shots.retain(|s| s.alive);
        self.shots = shots;
    }

    fn step_acids(&mut self, scene: &mut Scene) {
        let mut acids = std::mem::take(&mut self.acids);
        for a in &mut acids {
            if !a.alive {
                continue;
            }
            a.life -= TICK;
            a.pos = add(a.pos, mul(a.vel, TICK));
            if a.life <= 0.0 {
                a.alive = false;
                continue;
            }
            let hit_wall = self.world.depth(a.pos, a.radius, [6.0, 20.0]) > 0.0;
            let hit_player = self.player.alive && dist(a.pos, self.player.pos) <= a.radius + PLAYER_RADIUS;
            if hit_wall || hit_player {
                a.alive = false;
                let variant = self.rng.below(4);
                self.stamp(scene, a.pos, Decal::Acid, variant);
                scene.effects.burst(self.sheets.ichor, a.pos, 8.0, 3);
                if hit_player {
                    let dir = unit(a.vel, [0.0, 1.0]);
                    self.hurt_player(scene, a.damage, dir, 90.0);
                }
            }
        }
        acids.retain(|a| a.alive);
        self.acids = acids;
    }

    // ------------------------------------------------------------ enemies
    fn spawn_enemy(&mut self, scene: &mut Scene, kind: Foe, at: V) {
        let spec = kind.spec();
        let mut pos = self.world.push_out(at, spec.radius, [0.0, 24.0]);
        pos = self.push_out_props(pos, spec.radius);
        let facing = unit(sub(self.player.pos, pos), [0.0, 1.0]);
        let strafe = if self.rng.f() < 0.5 { -1.0 } else { 1.0 };
        let anim_t = self.rng.f() * 0.4;
        let cd = if kind == Foe::Spawner { 1.6 } else { 0.7 + self.rng.f() * 0.9 };
        self.enemies.push(Enemy { kind, pos, vel: [0.0, 0.0], facing, hp: spec.hp, max_hp: spec.hp, flash: 0.0, anim_t, cd, touch_cd: 0.4, fuse: 0.0, spawn_t: SPAWN_SECS, strafe, hurt_show: 0.0, speed: 0.0, alive: true });
        scene.effects.burst(self.sheets.dust, pos, 5.0, 4);
    }

    fn hurt_enemy(&mut self, scene: &mut Scene, i: usize, dmg: f32, dir: V, knock: f32) {
        let Some(e) = self.enemies.get(i).copied() else { return };
        if !e.alive {
            return;
        }
        let mass = e.kind.spec().mass.max(0.2);
        let dead = {
            let e = &mut self.enemies[i];
            e.hp -= dmg;
            e.flash = 1.0;
            e.hurt_show = 1.8;
            e.vel = add(e.vel, mul(dir, knock / mass));
            e.hp <= 0.0
        };
        self.note(What::Hit(e.pos));
        if dead {
            self.kill_enemy(scene, i);
        }
    }

    fn kill_enemy(&mut self, scene: &mut Scene, i: usize) {
        let Some(e) = self.enemies.get(i).copied() else { return };
        if !e.alive {
            return;
        }
        self.enemies[i].alive = false;
        self.player.kills += 1;
        let kind = e.kind;
        let pos = e.pos;
        let big = kind.spec().big;
        scene.effects.burst(self.sheets.ichor, pos, 10.0, if big { 24 } else { 9 });
        scene.effects.burst(self.sheets.hit, pos, 12.0, 1);
        let cells = if big { 6 } else { 3 };
        for _ in 0..cells {
            let off = [self.rng.range(-12.0, 12.0), self.rng.range(-9.0, 9.0)];
            let variant = self.rng.below(4);
            self.stamp(scene, add(pos, off), Decal::Ichor, variant);
        }
        self.drop_loot(pos, kind);
        if kind == Foe::Kamikaze {
            self.explode(scene, pos, kind.spec().blast, 34.0, 18.0);
        }
        scene.shake.kick(if big { 3.5 } else { 0.8 });
        self.note(What::Kill(pos, kind));
    }

    fn explode(&mut self, scene: &mut Scene, pos: V, radius: f32, foe_dmg: f32, player_dmg: f32) {
        self.flashes.push(Flash { pos, colour: [1.0, 0.6, 0.24], radius: radius * 2.2, strength: 1.4, left: 0.3, life: 0.3 });
        scene.shake.kick((radius / 12.0).clamp(2.0, 7.0));
        scene.effects.burst(self.sheets.spark, pos, 12.0, 26);
        scene.effects.burst(self.sheets.hit, pos, 12.0, 1);
        scene.effects.burst(self.sheets.ichor, pos, 8.0, 8);
        let smoke = Burst { tint: [255, 156, 70, 255], speed: [20.0, 90.0], up: [10.0, 50.0], gravity: -10.0, drag: 2.0, life: [0.3, 0.6], size: [2.2, 3.4], fade: 0.6, ..Burst::default() };
        scene.effects.burst_with(self.sheets.dust, pos, 10.0, 10, &smoke);
        for (dx, dy) in [(0.0, 0.0), (14.0, 0.0), (-14.0, 0.0), (0.0, 10.0), (0.0, -10.0), (12.0, 9.0), (-12.0, -9.0)] {
            let variant = self.rng.below(4);
            self.stamp(scene, add(pos, [dx, dy]), Decal::Scorch, variant);
        }
        for i in 0..self.enemies.len() {
            if !self.enemies[i].alive {
                continue;
            }
            let ep = self.enemies[i].pos;
            let er = self.enemies[i].kind.spec().radius;
            let d = dist(ep, pos);
            if d <= radius + er {
                let fall = 1.0 - 0.55 * (d / (radius + er)).clamp(0.0, 1.0);
                let dir = unit(sub(ep, pos), [0.0, 1.0]);
                self.hurt_enemy(scene, i, foe_dmg * fall, dir, 210.0 * fall);
            }
        }
        for i in 0..self.props.len() {
            if !self.props[i].alive {
                continue;
            }
            let d = dist(self.props[i].pos, pos);
            if d <= radius + self.props[i].radius {
                self.damage_prop(scene, i, foe_dmg * 1.6);
            }
        }
        if player_dmg > 0.0 && self.player.alive {
            let d = dist(self.player.pos, pos);
            if d <= radius * 0.85 {
                let fall = 1.0 - 0.5 * (d / (radius * 0.85)).clamp(0.0, 1.0);
                let dir = unit(sub(self.player.pos, pos), [0.0, 1.0]);
                self.hurt_player(scene, player_dmg * fall, dir, 190.0 * fall);
            }
        }
        self.note(What::Explode(pos));
    }

    fn damage_prop(&mut self, scene: &mut Scene, i: usize, dmg: f32) {
        let Some(p) = self.props.get(i).copied() else { return };
        if !p.alive {
            return;
        }
        let dead = {
            let p = &mut self.props[i];
            p.hp -= dmg;
            p.flash = 1.0;
            p.hp <= 0.0
        };
        scene.effects.burst(self.sheets.spark, p.pos, 8.0, 4);
        if !dead {
            return;
        }
        self.props[i].alive = false;
        let variant = self.rng.below(4);
        self.stamp(scene, p.pos, Decal::Scorch, variant);
        scene.effects.burst(self.sheets.dust, p.pos, 6.0, 6);
        self.note(What::Break(p.pos));
        match p.kind {
            PropKind::Barrel => self.explode(scene, p.pos, 56.0, 70.0, 10.0),
            PropKind::Crate => {
                let coins = 2 + self.rng.below(2);
                for _ in 0..coins {
                    self.drop_one(PickKind::Coin, p.pos, 1);
                }
                if self.rng.f() < 0.4 {
                    self.drop_one(PickKind::Ammo, p.pos, 1);
                }
                if self.player.hp < PLAYER_MAX_HP * 0.6 && self.rng.f() < 0.35 {
                    self.drop_one(PickKind::Medkit, p.pos, 1);
                }
            }
        }
    }

    fn drop_one(&mut self, kind: PickKind, pos: V, value: u32) {
        if self.pickups.len() >= MAX_PICKUPS {
            return;
        }
        let off = [self.rng.range(-11.0, 11.0), self.rng.range(-8.0, 8.0)];
        let at = self.push_out_props(add(pos, off), 4.0);
        self.pickups.push(Pickup { kind, pos: at, age: 0.0, value });
    }

    fn drop_loot(&mut self, pos: V, kind: Foe) {
        let n = kind.spec().coins;
        for _ in 0..n {
            self.drop_one(PickKind::Coin, pos, if kind.spec().big { 2 } else { 1 });
        }
        let frac = self.player.hp / PLAYER_MAX_HP;
        let med = if frac < 0.35 { 0.32 } else if frac < 0.6 { 0.15 } else { 0.07 };
        if self.rng.f() < med {
            self.drop_one(PickKind::Medkit, pos, 1);
        }
        if self.rng.f() < 0.13 {
            self.drop_one(PickKind::Ammo, pos, 1);
        }
        if self.player.armor < PLAYER_MAX_ARMOR && self.rng.f() < 0.05 {
            self.drop_one(PickKind::Armor, pos, 1);
        }
    }

    fn step_pickups(&mut self) {
        let ppos = self.player.pos;
        let alive = self.player.alive;
        let mut taken: Vec<usize> = Vec::new();
        for (i, pk) in self.pickups.iter_mut().enumerate() {
            pk.age += TICK;
            let d = sub(ppos, pk.pos);
            let l = len(d);
            if alive && l < PICKUP_MAGNET && l > 1.0 {
                let step = (160.0 * TICK).min(l);
                pk.pos = add(pk.pos, mul(d, step / l));
            }
            if alive && pk.age > 0.25 && l < PICKUP_TAKE {
                taken.push(i);
            }
        }
        for &i in taken.iter().rev() {
            let pk = self.pickups.remove(i);
            self.take_pickup(pk);
        }
    }

    fn take_pickup(&mut self, pk: Pickup) {
        match pk.kind {
            PickKind::Coin => {
                self.player.coins += pk.value;
            }
            PickKind::Medkit => {
                self.player.hp = (self.player.hp + 25.0).min(PLAYER_MAX_HP);
            }
            PickKind::Ammo => {
                for (n, w) in WEAPONS.iter().enumerate() {
                    let add = match w.kind {
                        WeaponKind::Shotgun => 8,
                        WeaponKind::Rifle => 32,
                        WeaponKind::Rocket => 1,
                        WeaponKind::Pistol => 0,
                    };
                    if w.ammo_max > 0 {
                        self.player.ammo[n] = (self.player.ammo[n] + add).min(w.ammo_max);
                    }
                }
            }
            PickKind::Armor => {
                self.player.armor = (self.player.armor + 20.0).min(PLAYER_MAX_ARMOR);
            }
        }
        self.pickups_taken += 1;
        self.note(What::Pickup(pk.kind, self.player.pos));
    }

    fn step_enemies(&mut self, scene: &mut Scene) {
        let ppos = self.player.pos;
        let p_alive = self.player.alive;
        let mut contacts: Vec<(usize, f32, V, f32)> = Vec::new();
        let mut spawns: Vec<(Foe, V)> = Vec::new();
        let mut acids_new: Vec<Acid> = Vec::new();
        let mut detonations: Vec<usize> = Vec::new();
        let keep = (-7.5 * TICK).exp();

        for i in 0..self.enemies.len() {
            let mut e = self.enemies[i];
            if !e.alive {
                continue;
            }
            let spec = e.kind.spec();
            e.flash = (e.flash - TICK * 9.0).max(0.0);
            e.hurt_show = (e.hurt_show - TICK).max(0.0);
            e.anim_t += TICK;
            e.cd -= TICK;
            e.touch_cd -= TICK;
            if e.spawn_t > 0.0 {
                e.spawn_t = (e.spawn_t - TICK).max(0.0);
                e.vel = mul(e.vel, keep);
                self.enemies[i] = e;
                continue;
            }
            let to = sub(ppos, e.pos);
            let d = len(to);
            let dir = unit(to, e.facing);
            e.facing = dir;
            let mut want: V = [0.0, 0.0];
            match e.kind {
                Foe::Runner | Foe::Brute => {
                    want = mul(dir, spec.speed);
                }
                Foe::Spitter => {
                    let tangent = [-dir[1] * e.strafe, dir[0] * e.strafe];
                    if d > 178.0 {
                        want = add(mul(dir, spec.speed), mul(tangent, spec.speed * 0.35));
                    } else if d < 112.0 {
                        want = add(mul(dir, -spec.speed * 0.85), mul(tangent, spec.speed * 0.3));
                    } else {
                        want = mul(tangent, spec.speed * 0.65);
                    }
                    if e.cd <= 0.0 && d < 340.0 && d > 36.0 && p_alive {
                        e.cd = 2.15;
                        e.flash = 0.8;
                        let start = add(e.pos, mul(dir, 7.0));
                        acids_new.push(Acid { pos: start, vel: mul(dir, 205.0), life: 2.0, damage: 9.0, radius: 4.0, alive: true });
                        self.note(What::Acid(start));
                    }
                }
                Foe::Kamikaze => {
                    if e.fuse > 0.0 {
                        e.fuse -= TICK;
                        want = mul(dir, spec.speed * 0.25);
                        if e.fuse <= 0.0 {
                            e.fuse = -1.0;
                            detonations.push(i);
                        }
                    } else if e.fuse == 0.0 {
                        e.speed = (e.speed + 95.0 * TICK).min(spec.speed);
                        want = mul(dir, e.speed);
                        if d < 25.0 && p_alive {
                            e.fuse = 0.32;
                        }
                    }
                }
                Foe::Spawner => {
                    if e.cd <= 0.0 && self.enemies.len() + spawns.len() < MAX_ENEMIES && p_alive {
                        e.cd = 2.6;
                        let a = self.rng.f() * TAU;
                        let at = add(e.pos, [a.cos() * 22.0, a.sin() * 15.0]);
                        spawns.push((Foe::Runner, at));
                    }
                }
            }
            let moved = self.world.move_circle(e.pos, mul(add(want, e.vel), TICK), spec.radius, [0.0, 24.0]);
            e.pos = self.push_out_props(moved.pos, spec.radius);
            e.vel = mul(e.vel, keep);
            if p_alive && matches!(e.kind, Foe::Runner | Foe::Spitter | Foe::Brute) {
                let dd = dist(ppos, e.pos);
                if dd <= spec.radius + PLAYER_RADIUS + 2.0 && e.touch_cd <= 0.0 {
                    e.touch_cd = spec.contact_cd;
                    contacts.push((i, spec.damage, unit(sub(ppos, e.pos), dir), spec.knock()));
                }
            }
            self.enemies[i] = e;
        }
        for (kind, at) in spawns {
            self.spawn_enemy(scene, kind, at);
        }
        for (i, dmg, dir, knock) in contacts {
            if self.player.alive && self.enemies.get(i).is_some_and(|e| e.alive) {
                self.hurt_player(scene, dmg, dir, knock);
            }
        }
        for i in detonations {
            if self.enemies.get(i).is_some_and(|e| e.alive) {
                self.kill_enemy(scene, i);
            }
        }
        // keep the crowd from standing in one another
        let n = self.enemies.len();
        for i in 0..n {
            if !self.enemies[i].alive || self.enemies[i].spawn_t > 0.0 {
                continue;
            }
            for j in (i + 1)..n {
                if !self.enemies[j].alive || self.enemies[j].spawn_t > 0.0 {
                    continue;
                }
                let (ki, kj) = (self.enemies[i].kind, self.enemies[j].kind);
                let (ri, rj) = (ki.spec().radius, kj.spec().radius);
                let d = sub(self.enemies[j].pos, self.enemies[i].pos);
                let l = len(d);
                let min = (ri + rj) * 0.9;
                if l < min {
                    let nrm = if l > 1e-3 { mul(d, 1.0 / l) } else { [(i as f32 * 1.7).cos(), (i as f32 * 1.7).sin()] };
                    let push = min - l;
                    let (mi, mj) = (ki.spec().mass.max(0.2), kj.spec().mass.max(0.2));
                    let wi = mj / (mi + mj);
                    let wj = mi / (mi + mj);
                    self.enemies[i].pos = sub(self.enemies[i].pos, mul(nrm, push * wi));
                    self.enemies[j].pos = add(self.enemies[j].pos, mul(nrm, push * wj));
                }
            }
            let ri = self.enemies[i].kind.spec().radius;
            // keep off the marine (he is not pushed)
            let d = sub(self.enemies[i].pos, ppos);
            let l = len(d);
            if l < ri + PLAYER_RADIUS && l > 1e-3 {
                self.enemies[i].pos = add(ppos, mul(d, (ri + PLAYER_RADIUS) / l));
            }
            let r = self.enemies[i].kind.spec().radius;
            self.enemies[i].pos = self.world.push_out(self.enemies[i].pos, r, [0.0, 24.0]);
            self.enemies[i].pos = self.push_out_props(self.enemies[i].pos, r);
        }
        self.enemies.retain(|e| e.alive);
    }

    fn push_out_props(&self, pos: V, r: f32) -> V {
        let mut p = pos;
        for _ in 0..2 {
            for prop in &self.props {
                if !prop.alive {
                    continue;
                }
                let d = sub(p, prop.pos);
                let l = len(d);
                let min = r + prop.radius;
                if l < min {
                    let nrm = if l > 1e-3 { mul(d, 1.0 / l) } else { [1.0, 0.0] };
                    p = add(prop.pos, mul(nrm, min));
                }
            }
        }
        p
    }

    /// Stamps a decal tile into the ground's tile layer. The tile number keeps the floor pattern (A or B) that
    /// was in the cell, and is ignored on walls, hazard bands, vents and non-floor details.
    fn stamp(&self, scene: &mut Scene, at: V, kind: Decal, variant: u32) {
        let Some(map) = scene.tiles.as_mut() else { return };
        let Some([c, r]) = map.cell_at(at) else { return };
        let cur = map.get(c, r).number();
        let floor = cur == 1 || cur == 2 || (9..=40).contains(&cur) || cur == 41 || cur == 42;
        if !floor {
            return;
        }
        let base: u16 = match kind {
            Decal::Ichor => 9,
            Decal::Blood => 17,
            Decal::Acid => 25,
            Decal::Scorch => 33,
        };
        let n = base + (variant % 4) as u16 + if (c + r) % 2 == 1 { 4 } else { 0 };
        map.set(c, r, Tile::new(n));
    }

    // ------------------------------------------------------------ drawing into the scene
    pub fn sync(&self, scene: &mut Scene) {
        let sh = &self.sheets;
        scene.sprites.clear();

        // props
        for p in &self.props {
            if !p.alive {
                continue;
            }
            let sheet = match p.kind {
                PropKind::Crate => sh.crate_sheet,
                PropKind::Barrel => sh.barrel,
            };
            let mut s = Sprite::new(sheet, 0, p.pos, 0.0);
            s.flash = p.flash;
            scene.sprites.push(s);
        }
        // shell casings stay on the floor
        for c in &self.shells {
            let mut s = Sprite::new(sh.shell, 0, c.pos, 0.0);
            s.spin = c.angle;
            scene.sprites.push(s);
        }
        // pickups bob a little once they have settled
        for pk in &self.pickups {
            let sheet = match pk.kind {
                PickKind::Coin => sh.coin,
                PickKind::Medkit => sh.medkit,
                PickKind::Ammo => sh.ammo,
                PickKind::Armor => sh.armor,
            };
            let mut s = Sprite::new(sheet, 0, pk.pos, 0.0);
            s.time = pk.age;
            s.alt = if pk.age > 0.25 { 2.0 + (pk.age * 3.0 + pk.pos[0] * 0.05).sin() * 1.4 } else { 0.0 };
            scene.sprites.push(s);
        }
        // aliens
        for e in &self.enemies {
            if !e.alive {
                continue;
            }
            let mut s = Sprite::new(sh.foe[e.kind as usize], sh.walk[e.kind as usize], e.pos, facing(e.facing));
            s.time = e.anim_t;
            s.flash = if e.spawn_t > 0.0 { (e.spawn_t / SPAWN_SECS * 0.85).clamp(0.0, 1.0) } else { e.flash };
            if e.kind == Foe::Kamikaze && e.fuse > 0.0 {
                s.flash = 0.55 + 0.45 * (self.time * 42.0).sin().abs();
                s.scale = 1.0 + 0.16 * (self.time * 34.0).sin();
            }
            scene.sprites.push(s);
        }
        // acid
        for a in &self.acids {
            if !a.alive {
                continue;
            }
            let mut s = Sprite::new(sh.acid, 0, a.pos, 0.0);
            s.alt = 9.0;
            s.time = self.time;
            scene.sprites.push(s);
        }
        // shots
        for shot in &self.shots {
            if !shot.alive {
                continue;
            }
            let (sheet, alt, time) = match shot.kind {
                ShotKind::Bullet => (sh.bullet, 12.0, 0.0),
                ShotKind::Rocket => (sh.rocket, 10.0, self.time),
            };
            let mut s = Sprite::new(sheet, 0, shot.pos, 0.0);
            s.alt = alt;
            s.spin = shot.vel[1].atan2(shot.vel[0]);
            s.scale = shot.scale;
            s.time = time;
            scene.sprites.push(s);
        }
        // the marine
        {
            let p = &self.player;
            let anim = if p.moving || p.dash_time > 0.0 { sh.player_run } else { sh.player_idle };
            let mut s = Sprite::new(sh.player, anim, p.pos, facing(self.aim));
            s.time = if p.moving || p.dash_time > 0.0 { p.walk_t } else { self.time };
            s.flash = p.flash;
            if !p.alive {
                s.tint = [150, 110, 110, 150];
            } else if p.dash_time > 0.0 {
                s.tint = [170, 236, 255, 210];
            } else if p.hurt_cd > 0.0 && (self.time * 34.0).sin() > 0.0 {
                s.tint = [255, 210, 205, 255];
            }
            scene.sprites.push(s);
        }
        // glowing lamps and flashes (the glow sheet is additive and a lamp)
        for (i, at) in lab::EMERGENCY.iter().enumerate() {
            let pulse = 0.55 + 0.35 * (self.time * 2.2 + i as f32 * 1.7).sin();
            let mut s = Sprite::new(sh.glow, 0, *at, 0.0);
            s.alt = 24.0;
            s.scale = 3.4;
            s.tint = [255, 62, 50, (pulse.clamp(0.0, 1.0) * 255.0) as u8];
            s.time = self.time;
            scene.sprites.push(s);
        }
        for at in lab::LAMPS {
            let mut s = Sprite::new(sh.glow, 0, at, 0.0);
            s.alt = 22.0;
            s.scale = 2.2;
            s.tint = [140, 190, 255, 64];
            s.time = self.time;
            scene.sprites.push(s);
        }
        for e in &self.enemies {
            if e.alive && e.kind == Foe::Spawner {
                let pulse = 0.65 + 0.35 * (self.time * 3.0 + e.pos[0]).sin();
                let mut s = Sprite::new(sh.glow, 0, e.pos, 0.0);
                s.alt = 14.0;
                s.scale = 2.6;
                s.tint = [96, 240, 84, (pulse.clamp(0.0, 1.0) * 160.0) as u8];
                s.time = self.time;
                scene.sprites.push(s);
            }
        }
        for f in &self.flashes {
            let k = (f.left / f.life).clamp(0.0, 1.0);
            let mut s = Sprite::new(sh.glow, 0, f.pos, 0.0);
            s.alt = 14.0;
            s.scale = (f.radius / 26.0).max(1.4);
            s.tint = [(f.colour[0] * 255.0) as u8, (f.colour[1] * 255.0) as u8, (f.colour[2] * 255.0) as u8, (k * 220.0) as u8];
            s.time = self.time;
            scene.sprites.push(s);
        }

        // lights. Flat sprites are lit by the engine at the ground point one whole sprite height below the pixel
        // (times the inverse squash, about 50 world px in y here), so the gameplay lights come in pairs: one for
        // the floor, and one shifted down the screen for the sprites that stand in it.
        scene.lights.clear();
        let p = self.player.pos;
        let cool = [0.86, 0.92, 1.0];
        if self.player.alive && self.flashlight_on {
            for (d, radius, strength) in [(16.0, 50.0, 1.0), (50.0, 44.0, 0.95), (88.0, 36.0, 0.82), (126.0, 26.0, 0.6)] {
                let at = add(p, mul(self.aim, d));
                scene.lights.push(Light { pos: at, radius, colour: cool, strength });
                scene.lights.push(Light { pos: add(at, [0.0, 32.0]), radius: radius * 0.88, colour: cool, strength: strength * 0.92 });
            }
        }
        scene.lights.push(Light { pos: add(p, [0.0, 12.0]), radius: if self.flashlight_on { 50.0 } else { 62.0 }, colour: [0.65, 0.78, 0.95], strength: if self.player.alive { if self.flashlight_on { 0.55 } else { 0.8 } } else { 0.0 } });
        scene.lights.push(Light { pos: add(p, [0.0, 30.0]), radius: 82.0, colour: [0.72, 0.82, 0.98], strength: if self.player.alive { 0.95 } else { 0.0 } });
        for (i, at) in lab::EMERGENCY.iter().enumerate() {
            let pulse = 0.55 + 0.35 * (self.time * 2.2 + i as f32 * 1.7).sin();
            scene.lights.push(Light { pos: *at, radius: 135.0, colour: [1.0, 0.25, 0.2], strength: 0.42 * pulse.clamp(0.2, 1.0) });
        }
        for at in lab::LAMPS {
            scene.lights.push(Light { pos: at, radius: 95.0, colour: [0.55, 0.72, 1.0], strength: 0.28 });
        }
        for e in &self.enemies {
            if e.alive && e.kind == Foe::Spawner {
                let pulse = 0.7 + 0.3 * (self.time * 3.0 + e.pos[0]).sin();
                scene.lights.push(Light { pos: add(e.pos, [0.0, 10.0]), radius: 78.0, colour: [0.5, 1.0, 0.4], strength: 0.65 * pulse });
                scene.lights.push(Light { pos: add(e.pos, [0.0, 44.0]), radius: 66.0, colour: [0.5, 1.0, 0.4], strength: 0.6 * pulse });
            }
        }
        for f in &self.flashes {
            let k = (f.left / f.life).clamp(0.0, 1.0);
            scene.lights.push(Light { pos: f.pos, radius: f.radius, colour: f.colour, strength: f.strength * k });
        }
    }
}

impl FoeSpec {
    fn knock(&self) -> f32 {
        match self.radius {
            r if r >= 12.0 => 190.0,
            _ => 150.0,
        }
    }
}

// ---------------------------------------------------------------- the stand-in marine (--bench)

/// Plays the whole game off-screen: picks a target, leads it a little, chooses a gun, kites away from the crowd,
/// grabs loot between waves and dashes when something gets too close. It never reads the keyboard.
pub struct Auto {
    strafe: f32,
    strafe_t: f32,
    switch_cd: f32,
    dash_requested: bool,
}

impl Auto {
    pub fn new() -> Auto {
        Auto { strafe: 1.0, strafe_t: 1.8, switch_cd: 0.0, dash_requested: false }
    }

    pub fn done(&self, g: &Game) -> bool {
        g.won || g.lost
    }

    pub fn frame(&mut self, g: &Game, dt: f32) -> Input {
        let mut input = Input { aim: g.aim, ..Input::default() };
        if g.won || g.lost || !g.player.alive {
            return input;
        }
        let p = &g.player;
        self.switch_cd = (self.switch_cd - dt).max(0.0);
        self.strafe_t -= dt;
        if self.strafe_t <= 0.0 {
            self.strafe = -self.strafe;
            self.strafe_t = 1.9;
        }
        if g.player.dash_cd > 0.05 {
            self.dash_requested = false;
        }

        // Who to shoot: the closest, with close kamikaze and spitters preferred a little.
        let mut target: Option<Enemy> = None;
        let mut target_d = f32::MAX;
        for e in &g.enemies {
            if !e.alive {
                continue;
            }
            let d = dist(e.pos, p.pos) - if e.spawn_t > 0.0 { 12.0 } else { 0.0 };
            let mut score = d;
            if e.kind == Foe::Kamikaze && (e.fuse > 0.0 || d < 95.0) {
                score *= 0.5;
            }
            if e.kind == Foe::Spawner {
                score *= 1.15;
            }
            if e.fuse > 0.0 && e.kind == Foe::Kamikaze {
                score *= 0.4;
            }
            if score < target_d {
                target_d = score;
                target = Some(*e);
            }
        }

        // Where to point a rocket: a brute, a nest, or a tight cluster.
        let mut rocket_at: Option<(V, i32)> = None;
        if g.player.ammo[3] > 0 {
            let mut best: (V, i32) = (g.aim, 0);
            for e in &g.enemies {
                if !e.alive {
                    continue;
                }
                let d = dist(e.pos, p.pos);
                if d < 86.0 || d > 520.0 {
                    continue;
                }
                let mut score = if e.kind.spec().big { 3 } else { 0 };
                for o in &g.enemies {
                    if o.alive && (o.pos != e.pos) && dist(o.pos, e.pos) < 62.0 {
                        score += 1;
                    }
                }
                if score > best.1 {
                    best = (e.pos, score);
                }
            }
            if best.1 >= 3 {
                rocket_at = Some(best);
            }
        }

        // Which gun.
        let desired = if let Some(t) = target {
            if rocket_at.is_some() {
                3
            } else if g.player.ammo[1] > 0 && dist(t.pos, p.pos) < 100.0 {
                1
            } else if g.player.ammo[2] > 0 {
                2
            } else {
                0
            }
        } else {
            0
        };
        if desired != g.player.weapon && self.switch_cd <= 0.0 {
            let n = WEAPON_COUNT as i32;
            let next = (g.player.weapon as i32 + 1) % n;
            input.switch = if next == desired as i32 { 1 } else { -1 };
            self.switch_cd = 0.07;
        }

        // Aim, with a little lead.
        let (aim_at, wide) = match (&rocket_at, target) {
            (Some((at, _)), _) => (*at, true),
            (None, Some(t)) => {
                let w = WEAPONS[desired.min(WEAPON_COUNT - 1)];
                let d = dist(t.pos, p.pos);
                let lead = (d / w.speed.max(1.0)).min(0.5) * 0.7;
                (add(t.pos, mul(t.vel, lead)), false)
            }
            (None, None) => (add(p.pos, mul(g.aim, 60.0)), false),
        };
        input.aim = unit(sub(aim_at, p.pos), g.aim);

        // Move: away from the crowd, round the target, toward loot when it is safe, and off the walls.
        let mut mv: V = [0.0, 0.0];
        let mut nearest_d = f32::MAX;
        let mut nearest_dir: V = [0.0, 0.0];
        for e in &g.enemies {
            if !e.alive || e.kind == Foe::Spawner {
                continue;
            }
            let away = sub(p.pos, e.pos);
            let d = len(away);
            if d < nearest_d {
                nearest_d = d;
                nearest_dir = unit(away, [1.0, 0.0]);
            }
            let reach = match e.kind {
                Foe::Kamikaze => 155.0,
                Foe::Brute => 140.0,
                _ => 110.0,
            };
            if d < reach && d > 0.01 {
                let w = (1.0 - d / reach).powi(2) * match e.kind {
                    Foe::Kamikaze => 4.2,
                    Foe::Brute => 2.6,
                    Foe::Spitter => 1.0,
                    Foe::Runner => 1.4,
                    Foe::Spawner => 0.0,
                };
                mv = add(mv, mul(mul(away, 1.0 / d), w));
            }
        }
        for prop in &g.props {
            if !prop.alive {
                continue;
            }
            let away = sub(p.pos, prop.pos);
            let d = len(away);
            if d < 34.0 && d > 0.01 {
                mv = add(mv, mul(mul(away, 1.0 / d), (1.0 - d / 34.0) * 0.9));
            }
        }
        if let Some(t) = target {
            let to = unit(sub(t.pos, p.pos), [1.0, 0.0]);
            let tangent = [-to[1] * self.strafe, to[0] * self.strafe];
            mv = add(mv, mul(tangent, 0.55));
        }
        // loot
        let mut pick: Option<Pickup> = None;
        let mut pick_d = f32::MAX;
        for pk in &g.pickups {
            let mut d = dist(pk.pos, p.pos);
            if pk.kind == PickKind::Medkit && p.hp < 70.0 {
                d *= 0.4;
            }
            if pk.kind == PickKind::Ammo && p.ammo[2] == 0 && p.ammo[1] == 0 {
                d *= 0.5;
            }
            let safe = nearest_d > 85.0 || d < 55.0;
            if safe && d < pick_d {
                pick_d = d;
                pick = Some(*pk);
            }
        }
        if let Some(pk) = pick {
            let toward = unit(sub(pk.pos, p.pos), [0.0, 0.0]);
            let w = if target.is_none() { 1.2 } else { 0.8 };
            mv = add(mv, mul(toward, w));
        }
        // walls
        let (w, h) = (lab::WORLD[0], lab::WORLD[1]);
        let margin = 92.0;
        if p.pos[0] < margin {
            mv[0] += (1.0 - p.pos[0] / margin) * 2.2;
        }
        if p.pos[0] > w - margin {
            mv[0] -= (1.0 - (w - p.pos[0]) / margin) * 2.2;
        }
        if p.pos[1] < margin {
            mv[1] += (1.0 - p.pos[1] / margin) * 2.2;
        }
        if p.pos[1] > h - margin {
            mv[1] -= (1.0 - (h - p.pos[1]) / margin) * 2.2;
        }
        // no target: when the floor is clean, drift to the middle
        if target.is_none() && pick.is_none() {
            let c = sub([w * 0.5, h * 0.5], p.pos);
            if len(c) > 12.0 {
                mv = add(mv, mul(unit(c, [0.0, 0.0]), 0.6));
            }
        }
        input.mv = if len(mv) > 0.12 { clamp_len(mv) } else { [0.0, 0.0] };

        // Dash when something is about to bite, or an acid glob is on top of us.
        let acid_near = g.acids.iter().any(|a| a.alive && dist(a.pos, p.pos) < 24.0);
        let danger = (nearest_d < 32.0 && target.is_some()) || acid_near;
        if danger && p.dash_cd <= 0.0 && p.dash_time <= 0.0 && !self.dash_requested {
            input.dash = true;
            self.dash_requested = true;
            if len(input.mv) < 0.2 {
                input.mv = nearest_dir;
            }
            input.mv = nearest_dir;
        }

        // Fire.
        if let Some(t) = target {
            let d = dist(t.pos, p.pos);
            let using = if desired == 3 && rocket_at.is_some() { 3 } else { g.player.weapon };
            let hold = !(using == 3 && d < 72.0) && !(wide && d < 72.0);
            input.fire = hold && d < 480.0 && nearest_d > -1.0;
            if input.fire && using == 3 && rocket_at.is_none() {
                // a rocket is selected but nothing worth blasting: wait for a different gun next frame
                input.fire = false;
            }
        }
        input
    }

    pub fn report(&self, g: &Game, cut: bool) -> bool {
        let foes = g.enemies.iter().filter(|e| e.alive).count();
        let won = g.won && !g.lost && foes == 0;
        let mut ok = true;
        let check = |ok: &mut bool, pass: bool, line: String| {
            println!("{}  {}", if pass { "PASS" } else { "FAIL" }, line);
            *ok &= pass;
        };
        check(&mut ok, won && !cut, if cut { format!("the stand-in marine ran out of frames on wave {}/{} with {} aliens left", g.wave + 1, WAVES, foes) } else if g.lost { format!("the stand-in marine was killed on wave {}/{} after {:.1} s ({} kills)", g.wave + 1, WAVES, g.time, g.player.kills) } else { format!("the stand-in marine cleared all {} waves in {:.1} s: {} kills, {:.0}/{:.0} HP, {:.0} armour, {} coins, {} trigger pulls, {} pickups", WAVES, g.time, g.player.kills, g.player.hp, PLAYER_MAX_HP, g.player.armor, g.player.coins, g.shots_fired, g.pickups_taken) });
        check(&mut ok, g.player.kills > 0 && g.shots_fired > 0, format!("the fight happened: {} trigger pulls, {} hits landed, {} kills, {} pickups taken", g.shots_fired, g.hits_landed, g.player.kills, g.pickups_taken));
        check(&mut ok, g.won || cut || g.lost, format!("the wave director finished: wave {}/{}, {} seconds of game time", g.wave + 1, WAVES, g.time));
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn load_assets() -> Assets {
        susuki::assets::load_packs(&[Path::new("assets"), Path::new("examples/sectorzero/assets")], None).expect("assets")
    }

    fn new_game() -> (Game, Scene, Assets) {
        let assets = load_assets();
        let mut scene = lab::build(&assets).expect("lab scene");
        let game = Game::new(&assets, &mut scene).expect("game");
        (game, scene, assets)
    }

    fn no_enemies(g: &mut Game) {
        g.enemies.clear();
        g.plans = vec![Vec::new(); WAVES];
    }

    #[test]
    fn player_cannot_leave_the_lab() {
        let (mut g, mut scene, assets) = new_game();
        no_enemies(&mut g);
        let input = Input { mv: [-1.0, 0.0], ..Input::default() };
        for _ in 0..600 {
            g.update(&mut scene, &assets, &input, 1.0 / 60.0);
        }
        assert!(g.player.pos[0] >= 16.0 + PLAYER_RADIUS - 0.01, "x {} went past the west wall", g.player.pos[0]);
    }

    #[test]
    fn armor_absorbs_damage_then_hp() {
        let (mut g, mut scene, _assets) = new_game();
        no_enemies(&mut g);
        let (hp, armor) = (g.player.hp, g.player.armor);
        g.hurt_player(&mut scene, 20.0, [1.0, 0.0], 0.0);
        assert!(g.player.armor < armor && g.player.hp < hp, "armour {} -> {}, hp {} -> {}", armor, g.player.armor, hp, g.player.hp);
        assert!((g.player.armor - 27.0).abs() < 1e-3, "65% of 20 goes to armour");
        assert!((g.player.hp - 93.0).abs() < 1e-3);
        // during the i-frames nothing lands
        let (hp2, armor2) = (g.player.hp, g.player.armor);
        g.hurt_player(&mut scene, 20.0, [1.0, 0.0], 0.0);
        assert_eq!((g.player.hp, g.player.armor), (hp2, armor2));
    }

    #[test]
    fn dash_is_invincible_and_has_a_cooldown() {
        let (mut g, mut scene, assets) = new_game();
        no_enemies(&mut g);
        g.update(&mut scene, &assets, &Input { mv: [1.0, 0.0], dash: true, ..Input::default() }, 1.0 / 120.0);
        assert!(g.player.dash_time > 0.0, "dash started");
        assert!(g.player.dash_cd > 0.0);
        let hp = g.player.hp;
        g.hurt_player(&mut scene, 20.0, [1.0, 0.0], 0.0);
        assert_eq!(g.player.hp, hp, "a dash passes through damage");
    }

    #[test]
    fn pistols_fire_damage_and_kill() {
        let (mut g, mut scene, assets) = new_game();
        no_enemies(&mut g);
        let at = add(g.player.pos, [64.0, 0.0]);
        g.enemies.push(Enemy { kind: Foe::Runner, pos: at, vel: [0.0; 2], facing: [-1.0, 0.0], hp: 26.0, max_hp: 26.0, flash: 0.0, anim_t: 0.0, cd: 9.0, touch_cd: 9.0, fuse: 0.0, spawn_t: 0.0, strafe: 1.0, hurt_show: 0.0, speed: 0.0, alive: true });
        let input = Input { aim: [1.0, 0.0], fire: true, ..Input::default() };
        for _ in 0..60 {
            g.update(&mut scene, &assets, &input, 1.0 / 60.0);
        }
        assert!(g.player.kills >= 1, "kills {} shots {}", g.player.kills, g.shots_fired);
        assert!(g.player.coins >= 1 || !g.pickups.is_empty(), "a kill drops loot");
    }

    #[test]
    fn shotgun_fires_seven_pellets() {
        let (mut g, mut scene, _assets) = new_game();
        no_enemies(&mut g);
        g.player.weapon = 1;
        g.player.ammo[1] = 5;
        g.fire_weapon(&mut scene, WEAPONS[1], [1.0, 0.0]);
        assert_eq!(g.shots.len(), 7, "one trigger pull is seven pellets");
    }

    #[test]
    fn stand_in_marine_clears_the_sector() {
        let (mut g, mut scene, assets) = new_game();
        let mut auto = Auto::new();
        let mut frames = 0;
        while !auto.done(&g) && frames < 60 * 90 {
            let input = auto.frame(&g, 1.0 / 60.0);
            g.update(&mut scene, &assets, &input, 1.0 / 60.0);
            frames += 1;
        }
        assert!(g.won && !g.lost, "auto did not win: wave {}/{}, {} foes, {:.0} hp, {} kills, {} frames", g.wave + 1, WAVES, g.enemies.len(), g.player.hp, g.player.kills, frames);
        assert!(g.player.coins > 0 || g.pickups_taken > 0, "loot was collected");
    }
}
