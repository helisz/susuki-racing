//! The rules: walk, light lanterns, and be done before night. No drawing but what goes into the scene.

use crate::meadow::{self, dist, LANTERNS, START};
use susuki::app::Keys;
use susuki::assets::Assets;
use susuki::collide::World;
use susuki::effects::Burst;
use susuki::scene::{facing, screen_to_world, Light, Motion, Object, Pusher, Scene};

/// Seconds from the start until night has fallen.
pub const LIMIT: f32 = 60.0;
/// The time of day at the start and when night has fallen (see `Sky::at`: 0.75 is sunset, from 0.86 it is night).
pub const DUSK: f32 = 0.755;
pub const NIGHT: f32 = 0.86;
const SPEED: f32 = 75.0;
pub const RADIUS: f32 = 6.0;
pub const BODY: [f32; 2] = [0.0, 30.0];
/// Px from the player's middle to a lantern's within which it can be lit.
pub const REACH: f32 = 30.0;
/// How far a lit lantern shines (it fades fast: most of it is in the inner half), and the seconds its light takes to spread.
const SHINE: f32 = 190.0;
const SPREAD: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    Won,
    Lost,
}

pub struct Lantern {
    pub pos: [f32; 2],
    object: usize,
    /// Seconds since it was lit.
    pub lit: Option<f32>,
}

pub struct Game {
    pub world: World,
    pub pos: [f32; 2],
    facing: [f32; 2],
    pub walking: bool,
    pub lanterns: Vec<Lantern>,
    /// Seconds played.
    pub clock: f32,
    pub end: Option<End>,
    /// Seconds since the end.
    pub over: f32,
    /// `--day` holds the time of day: for pictures.
    hold_day: Option<f32>,
    body: usize,
    /// Idle and running, as object definitions; and a lantern that burns, in the size of the unlit ones.
    looks: [usize; 2],
    burning: usize,
    spark: Option<usize>,
}

impl Game {
    /// `clock`: seconds already gone, 0 for a real game.
    pub fn new(assets: &Assets, clock: f32, hold_day: Option<f32>) -> Result<(Game, Scene), String> {
        let (mut scene, world, places) = meadow::build(assets, 11)?;
        let find = |id: &str| assets.def(id).ok_or_else(|| format!("no object called {id} in the assets: see the export command in main.rs"));
        let looks = [find("lamplighter-idle")?, find("lamplighter-run")?];
        let burning = assets.sized(find("lantern")?, 1.5);
        let pos = world.push_out(START, RADIUS, BODY);
        let body = scene.objects.len();
        // Motion::Free: the game moves it every frame
        scene.objects.push(Object { def: looks[0], paint: 0, pos, turn: 0.0, alt: 0.0, phase: 0.0, motion: Motion::Free, sway: None, flash: 0.0, solid: None, scale: 1.0, ..Object::default() });
        let lanterns = LANTERNS.iter().zip(places).map(|(l, object)| Lantern { pos: l.0, object, lit: None }).collect();
        let spark = assets.sprites.sheet("spark");
        let game = Game { world, pos, facing: [0.0, -1.0], walking: false, lanterns, clock, end: None, over: 0.0, hold_day, body, looks, burning, spark };
        game.show(&mut scene);
        scene.update(0.0);
        Ok((game, scene))
    }

    pub fn lit(&self) -> usize {
        self.lanterns.iter().filter(|l| l.lit.is_some()).count()
    }

    /// Seconds of dusk left.
    pub fn left(&self) -> f32 {
        (LIMIT - self.clock).max(0.0)
    }

    /// The nearest lantern that is not lit.
    pub fn nearest(&self) -> Option<usize> {
        let far = |n: &usize| dist(self.lanterns[*n].pos, self.pos);
        (0..self.lanterns.len()).filter(|&n| self.lanterns[n].lit.is_none()).min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The unlit lantern within reach, if there is one.
    pub fn at_hand(&self) -> Option<usize> {
        self.nearest().filter(|&n| dist(self.lanterns[n].pos, self.pos) <= REACH)
    }

    pub fn update(&mut self, scene: &mut Scene, keys: &Keys, cam_angle: f32, dt: f32) {
        for l in &mut self.lanterns {
            l.lit = l.lit.map(|t| t + dt);
        }
        self.walking = false;
        if self.end.is_some() {
            self.over += dt;
        } else {
            self.clock += dt;
            let long = (keys.mv[0].powi(2) + keys.mv[1].powi(2)).sqrt();
            if long > 0.1 {
                let d = screen_to_world([keys.mv[0] / long, keys.mv[1] / long], cam_angle);
                let step = SPEED * long.min(1.0) * dt;
                self.pos = self.world.move_circle(self.pos, [d[0] * step, d[1] * step], RADIUS, BODY).pos;
                self.facing = d;
                self.walking = true;
            }
            // E; the left mouse button or J; F or the right one; Space
            if keys.skills[1] || keys.primary || keys.skills[2] || keys.secondary {
                if let Some(n) = self.at_hand() {
                    self.light(scene, n);
                }
            }
            if self.lit() == self.lanterns.len() {
                self.end = Some(End::Won);
            } else if self.clock >= LIMIT {
                self.end = Some(End::Lost);
            }
        }
        self.show(scene);
    }

    fn light(&mut self, scene: &mut Scene, n: usize) {
        let l = &mut self.lanterns[n];
        l.lit = Some(0.0);
        let d = dist(l.pos, self.pos).max(0.01);
        self.facing = [(l.pos[0] - self.pos[0]) / d, (l.pos[1] - self.pos[1]) / d];
        if let Some(spark) = self.spark {
            let shape = Burst { speed: [4.0, 22.0], up: [14.0, 46.0], gravity: 12.0, life: [0.6, 1.3], scatter: 4.0, ..scene.effects.preset(spark) };
            scene.effects.burst_with(spark, l.pos, 26.0, 14, &shape);
        }
    }

    /// Writes the game into the scene: the player, the lanterns and their light, and the time of day.
    fn show(&self, scene: &mut Scene) {
        // The time of day is the game's clock, so it is set every frame and the engine's own day stands still. That
        // also starts a new game at dusk: the engine carries the old scene's time of day over a restart.
        // Dusk goes quickly at first, so that half the walk is in the dark.
        let gone = (self.clock / LIMIT).min(1.0);
        scene.day = Some(self.hold_day.unwrap_or(DUSK + (NIGHT - DUSK) * gone.powf(0.65)));
        scene.day_secs = 0.0;
        // Lights count as much as it is dark. A lantern lit at dusk should show at once, so that is taken out again.
        let dark = scene.sky().map_or(1.0, |s| s.dark).max(0.2);

        let body = &mut scene.objects[self.body];
        body.def = self.looks[self.walking as usize];
        body.pos = self.pos;
        body.turn = facing(self.facing);
        scene.pushers.clear();
        scene.pushers.push(Pusher { pos: self.pos, radius: 26.0, strength: 1.2 });

        scene.lights.clear();
        scene.lights.push(Light { pos: self.pos, radius: 52.0, colour: [1.0, 0.84, 0.62], strength: 0.55 });
        for (n, l) in self.lanterns.iter().enumerate() {
            let Some(t) = l.lit else { continue };
            scene.objects[l.object].def = self.burning;
            let k = 1.0 - (1.0 - (t / SPREAD).min(1.0)).powi(3);
            let flicker = 1.0 + 0.02 * (scene.time * 7.0 + n as f32 * 2.1).sin() + 0.015 * (scene.time * 12.7 + n as f32).sin();
            scene.lights.push(Light { pos: l.pos, radius: (24.0 + (SHINE - 24.0) * k) * flicker, colour: [1.3, 1.02, 0.66], strength: 1.0 / dark });
        }
    }
}
