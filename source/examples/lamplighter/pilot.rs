//! The stand-in player for `--bench`: it works the same keys a person does, and checks what happens.

use crate::game::{End, Game, BODY, LIMIT, RADIUS, REACH};
use crate::hud::{Hud, Screen, AFTER};
use crate::meadow::dist;
use susuki::app::Keys;
use susuki::scene::Scene;

pub struct Pilot {
    /// Lights this many lanterns, then stands still.
    wanted: usize,
    frame: usize,
    /// The frame each lantern was lit in, and the one the game ended in.
    log: Vec<usize>,
    ended: Option<usize>,
    /// How deep the player was ever in something solid, in px.
    deepest: f32,
    /// E is pressed once at the start, out of reach of any lantern: whether that lit one.
    early: Option<bool>,
    /// The scene's lights were always the player's own and one for each lit lantern.
    lights_match: bool,
    /// The time of day in the first frame and the last.
    day: [f32; 2],
    /// Seconds without getting nearer to the lantern it is going to, and the nearest it got.
    stuck: f32,
    best: f32,
}

impl Pilot {
    pub fn new(wanted: usize) -> Pilot {
        Pilot { wanted, frame: 0, log: Vec::new(), ended: None, deepest: 0.0, early: None, lights_match: true, day: [f32::NAN; 2], stuck: 0.0, best: f32::MAX }
    }

    /// The keys a person would hold now, with a camera that is not turned.
    fn keys(&mut self, game: &Game, dt: f32) -> Keys {
        let mut keys = Keys::default();
        keys.skills[1] = self.frame == 10;
        if game.lit() >= self.wanted {
            return keys;
        }
        let Some(n) = game.nearest() else { return keys };
        let (at, d) = (game.lanterns[n].pos, dist(game.lanterns[n].pos, game.pos));
        if d < REACH - 4.0 {
            keys.skills[1] = true;
            (self.stuck, self.best) = (0.0, f32::MAX);
            return keys;
        }
        // no nearer for a while: something is in the way, so it goes round it
        self.stuck = if d < self.best - 0.2 { 0.0 } else { self.stuck + dt };
        self.best = self.best.min(d);
        let to = [(at[0] - game.pos[0]) / d, (at[1] - game.pos[1]) / d];
        keys.mv = if self.stuck > 0.3 { [to[0] * 0.4 - to[1], to[1] * 0.4 + to[0]] } else { to };
        if self.stuck > 1.1 {
            (self.stuck, self.best) = (0.0, d);
        }
        keys
    }

    pub fn step(&mut self, game: &mut Game, scene: &mut Scene, cam_angle: f32, dt: f32) {
        self.frame += 1;
        let (before, keys) = (game.lit(), self.keys(game, dt));
        game.update(scene, &keys, cam_angle, dt);
        if self.frame == 10 {
            self.early = Some(game.lit() > 0);
        }
        if game.lit() > before {
            self.log.push(self.frame);
        }
        if game.end.is_some() && self.ended.is_none() {
            self.ended = Some(self.frame);
        }
        self.deepest = self.deepest.max(game.world.depth(game.pos, RADIUS, BODY));
        self.lights_match &= scene.lights.len() == 1 + game.lit();
        let day = scene.day.unwrap_or(f32::NAN);
        self.day = [if self.frame == 1 { day } else { self.day[0] }, day];
    }

    /// A second after the end screen has come up.
    pub fn done(&self, game: &Game) -> bool {
        game.over > AFTER + 1.0
    }

    /// Prints what happened; false if a check failed. A run cut short by `--frames` is not judged on its end.
    pub fn report(&self, game: &Game, hud: &Hud, cut: bool) -> bool {
        for (n, f) in self.log.iter().enumerate() {
            println!("frame {f}: lantern {} is lit", n + 1);
        }
        if let (Some(f), Some(end)) = (self.ended, game.end) {
            println!("frame {f}: {end:?}, with {:.1} s of {LIMIT:.0} s left", game.left());
        }
        let mut ok = true;
        let mut check = |name: &str, pass: bool, detail: String| {
            println!("{}  {name}: {detail}", if pass { "PASS" } else { "FAIL" });
            ok &= pass;
        };
        if let Some(lit) = self.early {
            check("E does nothing away from a lantern", !lit, format!("pressed at the start, a lantern lit: {lit}"));
        }
        check("the player is never inside anything solid", self.deepest < 0.05, format!("deepest {:.4} px", self.deepest));
        check("every lit lantern is a light, and no unlit one", self.lights_match, format!("{} lit at the end", game.lit()));
        if !cut {
            let (end, screen) = if self.wanted >= game.lanterns.len() { (End::Won, Screen::Won) } else { (End::Lost, Screen::Lost) };
            check("the stand-in player lit what it set out to", game.lit() == self.wanted, format!("{} of {}", game.lit(), self.wanted));
            check("the game ends as it should", game.end == Some(end), format!("{:?}, wanted {end:?}", game.end));
            check("the right screen is shown", hud.screen == screen, format!("{:?}", hud.screen));
            check("it got darker", self.day[1] > self.day[0], format!("time of day {:.3} to {:.3}", self.day[0], self.day[1]));
        }
        ok
    }
}
