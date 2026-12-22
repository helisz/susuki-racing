use crate::city::{safe, V};
use susuki::{
    assets::Assets,
    collide::{Arc, World},
    effects::Burst,
    scene::{self, Scene},
    ui::Ui,
};

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: V, s: f32) -> V {
    a.map(|x| x * s)
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: V) -> f32 {
    a[0].hypot(a[1])
}
fn unit(a: V) -> V {
    mul(a, 1. / len(a).max(0.001))
}
pub const COUNT: usize = 9;
mod feedback {
    include!("feedback.rs");
}
pub use feedback::Fx;

const FIGHTER_SCALE: f32 = 0.715;
const FLIGHT: f32 = 0.76;
#[derive(Clone, Copy)]
struct Hold {
    j: usize,
    from: V,
    exit: V,
}
const BODY: [f32; 2] = [1., 29.];
fn slide(w: &World, p: V, delta: V) -> V {
    let dest = w.move_circle(p, delta, 7., BODY).pos;
    if safe(dest) {
        dest
    } else if safe([dest[0], p[1]]) {
        [dest[0], p[1]]
    } else if safe([p[0], dest[1]]) {
        [p[0], dest[1]]
    } else {
        p
    }
}
fn clear(w: &World, a: V, b: V) -> bool {
    let v = sub(b, a);
    let steps = (len(v) / 4.).ceil() as usize;
    (1..steps).all(|i| w.depth(add(a, mul(v, i as f32 / steps as f32)), 2., [12., 29.]) < 0.01)
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Disc,
    Grab,
    Light,
    Heavy,
    Guard,
    Dodge,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Move {
    Cast,
    Grapple,
    Tossed,
    GettingUp,
    Ready,
    Stride,
    Sprint,
    Jab,
    Cross,
    Palm,
    Kick,
    Deflect,
    Dodge,
    Hurt,
    Down,
    Wind,
    Hook,
}
use Move::*;
impl Move {
    // The animation clock is independent of scene time (also during hit stop).
    fn clip(self) -> (&'static str, f32) {
        match self {
            Cast => ("cross", 0.31),
            Grapple => ("grapple", 0.91),
            Tossed => ("tossed", FLIGHT),
            GettingUp => ("down", 0.92),
            Ready => ("ready", 1.25),
            Stride => ("stride", 1.),
            Sprint => ("sprint", 1.),
            Jab => ("jab", 0.29),
            Cross => ("cross", 0.32),
            Palm => ("palm", 0.43),
            Kick => ("kick", 0.59),
            Deflect => ("deflect", 0.33),
            Dodge => ("dodge", 0.34),
            Hurt => ("hurt", 0.34),
            Down => ("down", 0.64),
            Wind => ("wind", 0.48),
            Hook => ("hook", 0.54),
        }
    }
    fn free(self) -> bool {
        matches!(self, Ready | Stride | Sprint)
    }
    fn contact(self) -> Option<f32> {
        match self {
            Jab | Cross | Hook => Some(4. / 11.),
            Palm | Kick => Some(5. / 11.),
            _ => None,
        }
    }
}
#[derive(Clone, Copy)]
struct Fighter {
    pos: V,
    dir: V,
    action: Move,
    time: f32,
    duration: f32,
    hp: i32,
    flash: f32,
    push: V,
    drive: f32,
    cool: f32,
}
impl Fighter {
    fn new(pos: V, dir: V, hp: i32) -> Self {
        Self {
            pos,
            dir: unit(dir),
            action: Ready,
            time: 0.,
            duration: Ready.clip().1,
            hp,
            flash: 0.,
            push: [0.; 2],
            drive: 0.,
            cool: 0.,
        }
    }
    fn start(&mut self, action: Move) {
        self.action = action;
        self.time = 0.;
        self.duration = action.clip().1;
        self.drive = 0.;
    }
    fn walk(&mut self, w: &World, dir: V, speed: f32, dt: f32) {
        let dest = if len(dir) > 0.01 {
            slide(w, self.pos, mul(dir, dt * speed))
        } else {
            self.pos
        };
        let distance = len(sub(dest, self.pos));
        if distance < 0.0001 {
            if self.action != Ready {
                self.start(Ready);
            }
            return;
        }
        let next = if speed > 120. { Sprint } else { Stride };
        if self.action != next {
            let phase = if matches!(self.action, Stride | Sprint) {
                self.time
            } else {
                0.
            };
            self.start(next);
            self.time = phase;
        }
        // While moving time is stride phase, measured after collision resolution.
        // Match the foot travel baked into the local-pixel sheets in fighters.js.
        let stride = if next == Sprint { 92. } else { 52. };
        self.pos = dest;
        self.time = (self.time + distance / (stride * FIGHTER_SCALE)).fract();
    }
    fn frame(self) -> usize {
        let t = self.time / self.duration;
        if self.action == GettingUp {
            return (11. * ((1. - t) * 1.46).clamp(0., 1.)).round() as usize;
        }
        if matches!(self.action, Grapple | Tossed) {
            if self.action == Grapple && self.duration < 0.4 {
                return (2. * (std::f32::consts::PI * t).sin()).round() as usize;
            }
            return (t.clamp(0., 1.) * 17.).round() as usize;
        }
        if matches!(self.action, Stride | Sprint) {
            return (t * 24.).round() as usize % 24;
        }
        if self.action == Ready {
            (t.fract() * 12.) as usize
        } else {
            (t.clamp(0., 1.) * 11.).round() as usize
        }
    }
    fn damage(&mut self, n: i32, dir: V, power: f32) {
        self.hp = (self.hp - n).max(0);
        self.start(if self.hp == 0 { Down } else { Hurt });
        self.dir = mul(dir, -1.);
        self.push = mul(dir, power);
        self.flash = 0.32;
        self.cool = 0.49;
    }
    fn advance(&mut self, w: &World, dt: f32, guard: bool, kicker: bool) -> bool {
        self.flash = (self.flash - dt * 6.).max(0.);
        self.cool = (self.cool - dt).max(0.);
        self.pos = slide(w, self.pos, mul(self.push, dt));
        self.push = mul(self.push, (-11. * dt).exp());
        if matches!(self.action, Stride | Sprint) {
            return false;
        }
        let prev = self.time;
        self.time += dt;
        if let Some(t) = self.action.contact() {
            let impact = t * self.duration;
            let travel = (self.time.min(impact) - prev.min(impact)) / impact;
            self.pos = slide(w, self.pos, mul(self.dir, self.drive * travel));
            if prev < impact && self.time >= impact {
                return true;
            }
        }
        if self.action == Dodge {
            let ease = |v: f32| 1. - (1. - (v / self.duration).min(1.)).powi(2);
            self.pos = slide(
                w,
                self.pos,
                mul(self.dir, 55. * (ease(self.time) - ease(prev))),
            );
        }
        if self.time >= self.duration {
            match self.action {
                Ready => self.time -= self.duration,
                Down | Tossed => self.time = self.duration,
                Deflect if guard => self.time = self.duration,
                Wind => {
                    self.start(if kicker { Kick } else { Hook });
                    self.drive = 3.;
                    self.cool = 1.5;
                }
                _ => self.start(Ready),
            }
        }
        false
    }
}
pub struct Fight {
    pub cues: Vec<&'static str>,
    disc: Option<feedback::Disc>,
    recharge: f32,
    actors: [Fighter; COUNT],
    hold: Option<Hold>,
    pub active: bool,
    pending: Option<(Command, f32)>,
    pub guard: bool,
    pub light: bool,
    chain: usize,
    link: f32,
    freeze: f32,
    turn: f32,
    perfect: f32,
    streak: usize,
    streak_time: f32,
    pub sound: Option<usize>,
}
impl Fight {
    pub fn new(center: V) -> Self {
        let left = [-60., -7.];
        let right = [78., 21.];
        Self {
            disc: None,
            recharge: 0.,
            cues: Vec::with_capacity(4),
            hold: None,
            actors: [
                Fighter::new(center, [1., 0.38], 100),
                Fighter::new(add(center, left), mul(left, -1.), 80),
                Fighter::new(add(center, right), mul(right, -1.), 80),
                Fighter::new(add(center, [-125., 30.]), [1., -0.24], 80),
                Fighter::new(add(center, [135., -23.]), [-1., 0.17], 80),
                Fighter::new(add(center, [-184., -23.]), [1., 0.], 80),
                Fighter::new(add(center, [184., 24.]), [-1., 0.], 80),
                Fighter::new(add(center, [-96., 42.]), [1., -0.1], 80),
                Fighter::new(add(center, [108., 41.]), [-1., -0.1], 80),
            ],
            active: false,
            pending: None,
            guard: false,
            light: false,
            chain: 0,
            link: 0.,
            freeze: 0.,
            turn: 0.35,
            perfect: 0.,
            streak: 0,
            streak_time: 0.,
            sound: None,
        }
    }
    pub fn enter(&mut self, at: V) {
        self.actors[0].pos = at;
    }
    pub fn health(&self) -> i32 {
        self.actors[0].hp
    }
    pub fn remaining(&self) -> usize {
        self.actors[1..].iter().filter(|e| e.hp > 0).count()
    }
    pub fn press(&mut self, c: Command) {
        self.pending = Some((c, 0.21));
        self.active = true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub fn kicking(&self) -> bool {
        self.actors[0].action == Kick
    }
    pub fn cancel_inputs(&mut self) {
        self.pending = None;
        self.guard = false;
        self.light = false;
    }
    fn target(&self, dir: V) -> Option<V> {
        let p = self.actors[0].pos;
        let score = |d: V| len(d) - dot(unit(d), dir) * 42.;
        self.actors[1..]
            .iter()
            .filter(|f| f.hp > 0)
            .map(|f| sub(f.pos, p))
            .filter(|&v| len(v) < 128.)
            .min_by(|&a, &b| score(a).total_cmp(&score(b)))
    }
    // Lock a single nearby target. The exit direction can be steered until release.
    fn grab(&mut self, w: &World, dir: V) {
        let h = self.actors[0];
        let choice = (1..COUNT)
            .filter(|&j| {
                let e = self.actors[j];
                e.hp > 0
                    && e.action != GettingUp
                    && len(sub(e.pos, h.pos)) <= 42.
                    && clear(w, h.pos, e.pos)
            })
            .min_by(|&a, &b| {
                let score = |j: usize| {
                    let v = sub(self.actors[j].pos, h.pos);
                    len(v) - 12. * dot(unit(v), dir)
                };
                score(a).total_cmp(&score(b))
            });
        let Some(j) = choice else {
            // A missed grab is a short reach without damage.
            self.actors[0].start(Grapple);
            self.actors[0].duration = 0.28;
            self.cue("swish");
            self.sound = Some(9);
            return;
        };
        let v = sub(self.actors[j].pos, h.pos);
        let toward = unit(v);
        self.hold = Some(Hold {
            j,
            from: v,
            exit: mul(toward, -1.),
        });
        self.actors[0].start(Grapple);
        self.actors[0].dir = toward;
        self.actors[j].start(Tossed);
        self.actors[j].push = [0.; 2];
        self.actors[j].dir = mul(toward, -1.);
        self.cue("grab");
        self.turn = 0.98;
        self.chain = 0;
        self.sound = Some(9);
    }
    fn throw_step(&mut self, w: &World, s: &mut Scene, fx: Fx, dir: V) {
        let Some(mut hold) = self.hold else { return };
        let j = hold.j;
        let h = self.actors[0];
        let t = (h.time / FLIGHT).min(1.);
        let u = ((t - 0.18) / 0.82).clamp(0., 1.);
        if t < 0.44 && len(dir) > 0.1 {
            hold.exit = dir;
            self.hold = Some(hold)
        }
        let incoming = unit(hold.from);
        let turn = |a: V, b: V, u: f32| {
            let alpha = a[1].atan2(a[0]);
            let delta = (b[1].atan2(b[0]) - alpha).rem_euclid(std::f32::consts::TAU);
            let beta = alpha
                + u * if delta > std::f32::consts::PI + 0.001 {
                    delta - std::f32::consts::TAU
                } else {
                    delta
                };
            [beta.cos(), beta.sin()]
        };
        let pivot = ((t - 0.19) / 0.4).clamp(0., 1.);
        self.actors[0].dir = turn(incoming, hold.exit, pivot);
        let carry = mul(incoming, len(hold.from) * (1. - (t / 0.49).min(1.)).powi(2));
        let launch = mul(hold.exit, 65. * ((t - 0.46) / 0.54).max(0.));
        let side = mul(
            [-incoming[1], incoming[0]],
            7. * (u * std::f32::consts::PI).sin(),
        );
        let target = add(h.pos, add(side, add(carry, launch)));
        let e = &mut self.actors[j];
        e.dir = turn(mul(incoming, -1.), hold.exit, pivot);
        let delta = sub(target, e.pos);
        e.pos = slide(w, e.pos, mul(delta, (3. / len(delta).max(0.01)).min(1.)));
        if t < 1. {
            return;
        }
        let land = e.pos;
        self.hold = None;
        for k in 1..COUNT {
            let other = self.actors[k];
            if k != j
                && (other.hp == 0 || len(sub(other.pos, land)) > 24. || !clear(w, land, other.pos))
            {
                continue;
            }
            let hit = &mut self.actors[k];
            hit.damage(
                if k == j { 48 } else { 25 },
                hold.exit,
                if k == j { 52. } else { 194. },
            );
            if k == j {
                hit.dir = hold.exit;
                if hit.hp == 0 {
                    hit.time = hit.duration;
                } else {
                    hit.start(GettingUp)
                }
            }
            self.streak += 1;
        }
        self.streak_time = 1.35;
        self.cue("slam");
        fx.landing(s, land);
        self.impact(s, fx.spark, land, 7);
        self.bleed(s, fx.blood, land, hold.exit, 5., true);
    }
    fn bleed(&self, s: &mut Scene, blood: usize, pos: V, d: V, z: f32, big: bool) {
        let shape = Burst {
            dir: d,
            cone: 1.04,
            speed: [28., if big { 115. } else { 78. }],
            up: [8., 72.],
            size: [1.18, 0.64],
            life: [0.58, 1.42],
            gravity: 365.,
            scatter: 3.,
            spin: [-6., 6.],
            tint: [255, 19, 49, 255],
            ..Burst::preset("blood")
        };
        s.effects
            .burst_with(blood, pos, z, if big { 16 } else { 8 }, &shape);
    }

    fn control(&mut self, w: &World, dir: V, run: bool, dt: f32) {
        let hero = self.actors[0];
        let a = hero.action;
        let command = self.pending.map(|q| q.0).or(if self.guard {
            Some(Command::Guard)
        } else if self.light {
            Some(Command::Light)
        } else {
            None
        });
        let recovery = a.contact().is_some() && hero.time > hero.duration * 0.72;
        let guarding = a == Deflect
            && hero.time > 0.17
            && command.is_some()
            && command != Some(Command::Guard);
        if !a.free() && !guarding && !(recovery && command.is_some()) {
            return;
        }
        if command == Some(Command::Disc) {
            self.pending = None;
            self.launch(w, dir);
            return;
        }
        if command == Some(Command::Grab) {
            self.pending = None;
            self.grab(w, dir);
            return;
        }
        let threat = self.actors[1..]
            .iter()
            .find(|f| matches!(f.action, Wind | Hook | Kick));
        let target = if command == Some(Command::Guard) && len(dir) < 0.01 {
            threat
                .map(|f| sub(f.pos, hero.pos))
                .or_else(|| self.target(dir))
        } else {
            self.target(dir)
        };
        let h = &mut self.actors[0];
        if let Some(cmd) = command {
            self.pending = None;
            if cmd == Command::Dodge {
                h.dir = if len(dir) > 0.01 {
                    dir
                } else {
                    mul(target.map(unit).unwrap_or(h.dir), -1.)
                };
                h.start(Dodge);
                self.cue("dash");
                self.sound = Some(9);
                return;
            }
            if let Some(v) = target {
                h.dir = unit(v);
            } else if len(dir) > 0.01 {
                h.dir = dir
            }
            if cmd == Command::Guard {
                h.start(Deflect);
                return;
            }
            let attack = if cmd == Command::Heavy {
                self.chain = 0;
                Kick
            } else {
                let m = [Jab, Cross, Palm][self.chain];
                self.chain = (self.chain + 1) % 3;
                m
            };
            self.link = 0.67;
            h.start(attack);
            let max = if attack == Kick { 26. } else { 23. };
            h.drive = target.map_or(9., |v| (len(v) - 23.).clamp(0., max));
            self.cue(if attack == Kick { "sweep" } else { "swish" });
            self.sound = Some(9);
        } else {
            if len(dir) > 0.01 {
                h.dir = dir
            } else if self.active {
                if let Some(v) = target {
                    h.dir = unit(v)
                }
            }
            h.walk(w, dir, if run { 167. } else { 67. }, dt);
        }
    }
    fn rivals(&mut self, w: &World, dt: f32) {
        let hero = self.actors[0];
        if !self.active || hero.hp == 0 {
            return;
        }
        let mut busy = self.hold.is_some()
            || self.actors[1..]
                .iter()
                .any(|e| matches!(e.action, Wind | Hook | Kick));
        // The nearest four engage. Others circle outside and fill gaps as fighters drop.
        let mut order: Vec<_> = (1..COUNT).filter(|&j| self.actors[j].hp > 0).collect();
        order.sort_unstable_by(|&a, &b| {
            len(sub(self.actors[a].pos, hero.pos))
                .total_cmp(&len(sub(self.actors[b].pos, hero.pos)))
        });
        order.truncate(4);
        for (i, e) in self.actors[1..].iter_mut().enumerate() {
            if !e.action.free() {
                continue;
            }
            let diff = sub(hero.pos, e.pos);
            let dist = len(diff);
            e.dir = unit(diff);
            if dist > 305. {
                e.walk(w, [0.; 2], 0., dt);
                continue;
            }
            let reserve = !order.contains(&(i + 1));
            let approach = if reserve {
                83. + (i % 3) as f32 * 11.
            } else if busy || e.cool > 0. {
                47. + (i % 2) as f32 * 9.
            } else {
                26.
            };
            if !reserve
                && !busy
                && dist < 29.
                && self.turn <= 0.
                && e.cool <= 0.
                && clear(w, e.pos, hero.pos)
            {
                e.start(Wind);
                busy = true;
                self.turn = 1.24;
            } else {
                let side = if i % 2 == 0 { 1. } else { -1. };
                let tangent = [-side * e.dir[1], side * e.dir[0]];
                let mut step = if dist > approach {
                    e.dir
                } else if dist < 18. {
                    mul(e.dir, -1.)
                } else if busy || reserve {
                    tangent
                } else {
                    [0.; 2]
                };
                if w.depth(add(e.pos, mul(step, 8.)), 7., BODY) > 0.1 {
                    step = tangent
                }
                e.walk(w, step, if dist > approach { 74. } else { 34. }, dt);
            }
        }
    }

    fn impact(&mut self, s: &mut Scene, spark: usize, pos: V, sound: usize) {
        let parry = sound == 8;
        let heavy = sound == 7 || parry;
        let count = if heavy { 9 } else { 4 };
        self.freeze = if heavy { 0.082 } else { 0.046 };
        self.sound = Some(sound);
        s.shake.kick(if heavy { 3.1 } else { 1.35 });
        let burst = Burst {
            tint: if parry {
                [98, 255, 234, 255]
            } else {
                [255, 192, 99, 255]
            },
            speed: [48., 149.],
            up: [-44., 115.],
            gravity: 360.,
            life: [0.065, 0.2],
            ..Burst::default()
        };
        s.effects.burst_with(
            spark,
            pos,
            if self.hold.is_none() && self.actors[0].action == Grapple {
                4.
            } else {
                21.
            },
            count,
            &burst,
        );
    }
    fn strike(&mut self, w: &World, s: &mut Scene, fx: Fx, i: usize) {
        let (spark, blood) = (fx.spark, fx.blood);
        let atk = self.actors[i];
        let kick = atk.action == Kick;
        let big = kick || atk.action == Palm;
        let arc = Arc {
            origin: atk.pos,
            dir: atk.dir,
            reach: if kick { 24. } else { 22. },
            half_angle: if kick { 1.46 } else { 0.66 },
            z: BODY,
        };
        for j in 0..COUNT {
            let target = self.actors[j];
            if (i == 0) == (j == 0)
                || target.hp <= 0
                || matches!(target.action, Dodge | Grapple | Tossed)
                || !arc.hits_circle(target.pos, 6.)
                || !clear(w, atk.pos, target.pos)
            {
                continue;
            }
            let d = unit(sub(target.pos, atk.pos));
            let hit = add(target.pos, mul(d, -4.));
            if j == 0 && target.action == Deflect && dot(target.dir, d) < -0.18 {
                if target.time <= 0.17 {
                    self.actors[i].damage(10, mul(d, -1.), 75.);
                    if self.actors[i].hp > 0 {
                        self.actors[i].duration = 1.;
                    }
                    self.perfect = 0.64;
                    self.cue("parry");
                    fx.flash(s, fx.parry, hit, 20., 1., 0.32, 0.);
                    self.impact(s, spark, hit, 8);
                } else {
                    self.actors[0].push = mul(d, 79.);
                    self.cue("block");
                    fx.flash(s, fx.parry, hit, 19., 0.48, 0.16, 0.);
                    self.impact(s, spark, hit, 6);
                }
                return;
            }
            let damage = if j == 0 {
                20
            } else {
                match atk.action {
                    Jab => 17,
                    Cross => 21,
                    Palm => 27,
                    Kick => 35,
                    _ => 20,
                }
            };
            self.actors[j].damage(damage, d, if big { 242. } else { 61. });
            self.cue(match atk.action {
                Kick => "kick",
                Palm => "palm",
                Jab => "jab",
                _ => "cross",
            });
            fx.flash(
                s,
                fx.contact,
                hit,
                19.,
                if big { 1.05 } else { 0.62 },
                if big { 0.17 } else { 0.12 },
                d[1].atan2(d[0]) + fx.yaw,
            );
            fx.puff(s, hit, d, big);
            self.bleed(s, blood, hit, d, 19., big);
            if j == 0 {
                self.streak = 0;
                self.chain = 0;
            } else {
                self.streak += 1;
                self.streak_time = 1.35;
            }
            self.impact(
                s,
                spark,
                hit,
                if big || self.actors[j].hp == 0 { 7 } else { 6 },
            );
        }
    }
    pub fn tick(
        &mut self,
        w: &World,
        s: &mut Scene,
        fx: Fx,
        pos: V,
        dir: V,
        run: bool,
        dt: f32,
    ) -> V {
        self.cues.clear();
        self.actors[0].pos = pos;
        let moving = len(dir) > 0.01;
        if moving || self.guard || self.light {
            self.active = true
        }
        let input = if moving { unit(dir) } else { [0.; 2] };
        let n = (dt * 120.).ceil() as usize;
        for _ in 0..n {
            let step = dt / n as f32;
            if self.freeze > 0. {
                self.freeze -= step;
                continue;
            }
            self.turn -= step;
            self.link -= step;
            if self.link <= 0. {
                self.chain = 0
            }
            self.perfect -= step;
            self.streak_time -= step;
            if self.streak_time <= 0. {
                self.streak = 0
            }
            let before = self.actors[0];
            self.control(w, input, run, step);
            let player = self.actors[0];
            if player.action == Sprint
                && (before.action != Sprint || (before.time < 0.5) != (player.time < 0.5))
            {
                let side = if player.time < 0.5 { -1. } else { 1. };
                let foot = add(
                    add(player.pos, mul(player.dir, 6.)),
                    mul([player.dir[1], -player.dir[0]], side * 2.),
                );
                let rain = Burst {
                    dir: mul(player.dir, -1.),
                    cone: 1.45,
                    speed: [12., 40.],
                    up: [11., 29.],
                    gravity: 255.,
                    life: [0.085, 0.19],
                    size: [0.55, 0.25],
                    tint: [94, 175, 218, 156],
                    ..Burst::default()
                };
                s.effects.burst_with(fx.spark, foot, 0.5, 4, &rain);
            }
            if let Some((c, t)) = self.pending {
                self.pending = (t > step).then_some((c, t - step));
            }
            self.rivals(w, step);
            self.fly(w, s, fx, step);
            for i in 0..COUNT {
                let f = self.actors[i];
                let crossed = |t: f32| f.time < t && f.time + step >= t;
                if f.action == Kick && crossed(0.17) {
                    fx.flash(
                        s,
                        fx.sweep,
                        f.pos,
                        16.,
                        1.,
                        0.22,
                        f.dir[1].atan2(f.dir[0]) + fx.yaw,
                    );
                    if i > 0 {
                        self.cue("sweep");
                    }
                }
                if f.action == Hook && crossed(0.1) {
                    self.cue("swish");
                }
                if f.action == Down && crossed(0.31) {
                    fx.landing(s, f.pos);
                    self.cue("fall");
                }
                if f.action == Dodge && crossed(0.025) {
                    fx.puff(s, f.pos, mul(f.dir, -1.), false);
                }
                if self.actors[i].advance(w, step, i == 0 && self.guard, i % 2 == 0) {
                    self.strike(w, s, fx, i);
                    if self.freeze > 0. {
                        break;
                    }
                }
            }
            self.throw_step(w, s, fx, input);
            // Let dodges cross a rival, but keep standing silhouettes separate.
            for j in 1..COUNT {
                for i in 0..j {
                    let a = self.actors[i];
                    let b = self.actors[j];
                    if a.hp == 0
                        || b.hp == 0
                        || a.action == Dodge
                        || a.action == Tossed
                        || b.action == Tossed
                    {
                        continue;
                    }
                    let v = sub(b.pos, a.pos);
                    if len(v) < 19. {
                        let away = if len(v) < 0.01 { a.dir } else { unit(v) };
                        self.actors[j].pos = slide(w, b.pos, mul(away, 19. - len(v)));
                    }
                }
            }
        }
        if let Some(d) = &self.disc {
            if d.age >= 0. {
                fx.flash(s, fx.disc, d.pos, 17., 1., 0.082, d.age * 11.);
            }
        }
        self.actors[0].pos
    }
    pub fn sync(&self, a: &Assets, s: &mut Scene, ids: [usize; COUNT]) {
        for (i, (f, id)) in self.actors.iter().zip(ids).enumerate() {
            let o = &mut s.objects[id];
            o.pos = f.pos;
            o.turn = scene::facing(f.dir);
            o.flash = f.flash;
            // Both civilian sheets are 32-33 pixels tall. The posed stacks are 45-46.
            o.scale = FIGHTER_SCALE;
            o.alt = if f.action == Tossed {
                let t = ((f.time / FLIGHT - 0.18) / 0.82).clamp(0., 1.);
                4. * t * (1. - t) * 22.
            } else {
                0.
            };
            let prefix = if i == 0 { "shin_" } else { "oni_" };
            o.def = a.def(&format!("{}{}", prefix, f.action.clip().0)).unwrap();
            // The source sheets run at 10 fps. Select the exact pose after Scene::update.
            o.phase = (f.frame() as f32 + 0.5) / 10. - s.time;
            s.pushers[i].pos = f.pos;
        }
    }
    pub fn hud(&self, ui: &mut Ui) {
        let mint = [108, 255, 220, 255];
        let back = [5, 12, 24, 226];
        if !self.active {
            return;
        }
        let h = self.actors[0];
        if self.remaining() == 0 {
            return;
        }
        if h.hp == 0 {
            ui.rect(255., 312., 130., 19., back);
            ui.centred(318., 1., mint, "ENTER   RETRY");
            return;
        }
        for i in 0..5 {
            let x = 22. + i as f32 * 15.;
            ui.rect(x - 1., 21., 15., 6., back);
            if h.hp > i * 20 {
                ui.rect(x, 22., 13., 4., mint);
            }
        }
        if self.perfect > 0. {
            ui.text(22., 35., 1., mint, "PARRY");
        } else if self.streak > 1 {
            ui.text(22., 35., 1., mint, &format!("{} X", self.streak));
        }
        for e in &self.actors[1..] {
            if e.hp == 0 {
                continue;
            }
            let [x, y] = ui.over(e.pos, 33.);
            let y = y - 7.;
            let attacking = e.action.contact().is_some_and(|t| e.time <= t * e.duration);
            let wind = e.action == Wind || attacking;
            if wind || e.hp < 80 {
                ui.rect(x - 13., y, 26., 4., back);
                if wind {
                    let u = if attacking { 1. } else { e.time / e.duration };
                    ui.rect(x - 12., y + 1., 24. * u, 2., [255, 198, 72, 255]);
                } else {
                    ui.rect(
                        x - 12.,
                        y + 1.,
                        24. * e.hp as f32 / 80.,
                        2.,
                        [255, 98, 78, 255],
                    );
                }
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::city::{Game, BLOCKS};
    fn setup() -> (Assets, Game) {
        let a = susuki::assets::load(&crate::art(), None).unwrap();
        let g = Game::new(&a);
        (a, g)
    }
    fn frames(g: &mut Game, a: &Assets, n: usize) {
        for _ in 0..n {
            g.tick(a, [0.; 2], false, 1. / 60.)
        }
    }
    #[test]
    fn victory_clears_combat_hud_and_allows_dashes() {
        let (a, mut g) = setup();
        for rival in &mut g.fight.actors[1..] {
            rival.hp = 0;
        }
        let x = g.pos[0];
        for dir in [-1., 1.] {
            let from = g.pos[0];
            g.fight.press(Command::Dodge);
            g.tick(&a, [dir, 0.], false, 1. / 60.);
            frames(&mut g, &a, 22);
            assert!((g.pos[0] - from) * dir > 50.);
        }
        assert!((g.pos[0] - x).abs() < 1.);
        assert!(g.fight.active);
        let mut ui = Ui::default();
        g.fight.hud(&mut ui);
        assert!(ui.quads.is_empty());
    }
    #[test]
    fn planted_feet_follow_distance_and_keep_phase_on_shift() {
        let w = World::new(vec![]);
        let mut f = Fighter::new(BLOCKS[0], [1., 0.], 100);
        for (speed, cycle, action) in [(67., 52., Stride), (167., 92., Sprint), (67., 52., Stride)]
        {
            for _ in 0..15 {
                let phase = if f.action == Ready { 0. } else { f.time };
                let old = f.pos;
                f.walk(&w, [1., 0.], speed, 1. / 60.);
                f.advance(&w, 1. / 60., false, false);
                assert_eq!(f.action, action);
                assert!(f.frame() < 24);
                let travelled = (f.time - phase).rem_euclid(1.) * cycle * FIGHTER_SCALE;
                assert!((travelled - len(sub(f.pos, old))).abs() < 0.001);
            }
        }
        f.walk(&w, [0.; 2], 67., 1. / 60.);
        assert_eq!(f.action, Ready);
    }
    #[test]
    fn idle_pause_and_retry() {
        let (a, mut g) = setup();
        for i in 0..6 {
            g.visit(i);
            frames(&mut g, &a, 120);
            assert!(!g.fight.active);
            assert_eq!(g.fight.actors[0].hp, 100);
            g.fight.active = true;
            frames(&mut g, &a, 900);
            assert_eq!(g.fight.actors[0].action, Down, "block {}", i);
            g.visit(i);
            assert_eq!(g.pos, BLOCKS[i]);
            assert_eq!(g.fight.actors[0].hp, 100);
        }
        g.fight.press(Command::Heavy);
        g.paused = true;
        frames(&mut g, &a, 30);
        assert_eq!(g.fight.actors[0].action, Ready);
    }
    #[test]
    fn light_chain_and_kick() {
        let (a, mut g) = setup();
        // Keep this a single-target combo test; a closer flanker can take the finisher.
        for f in &mut g.fight.actors[2..] {
            f.hp = 0;
            f.start(Down);
            f.time = f.duration;
        }
        let start = add(g.pos, [-40., 0.]);
        g.fight.actors[1].pos = start;
        g.fight.light = true;
        g.fight.press(Command::Light);
        frames(&mut g, &a, 11);
        assert_eq!(g.fight.actors[1].hp, 63);
        frames(&mut g, &a, 16);
        assert_eq!(g.fight.actors[1].hp, 42);
        frames(&mut g, &a, 21);
        assert_eq!(g.fight.actors[1].hp, 15);
        g.fight.light = false;
        g.fight.press(Command::Heavy);
        frames(&mut g, &a, 30);
        assert_eq!(g.fight.actors[1].action, Down);
        assert!(g.fight.streak >= 4);
    }
    #[test]
    fn disc_returns_and_cannot_double_hit() {
        let (a, mut g) = setup();
        assert_eq!(g.fight.actors.len(), 9);
        g.fight.press(Command::Disc);
        frames(&mut g, &a, 1);
        assert!(g.fight.cues.contains(&"disc"));
        frames(&mut g, &a, 20);
        assert!(g.fight.disc.is_some());
        assert_eq!(g.fight.actors[1].hp, 44);
        assert!(g
            .scene
            .effects
            .particles
            .iter()
            .any(|p| p.kind == a.sprites.sheet("dust").unwrap()));
        frames(&mut g, &a, 68);
        assert!(g.fight.disc.is_none());
        assert_eq!(g.fight.actors[1].hp, 44);
    }
    #[test]
    fn grapple_and_land_on_another_rival() {
        let (a, mut g) = setup();
        g.fight.press(Command::Grab);
        frames(&mut g, &a, 20);
        assert!(g.fight.hold.is_none());
        g.visit(0);
        g.fight.actors[1].pos = add(g.pos, [-28., 0.]);
        g.fight.actors[2].pos = add(g.pos, [65., 0.]);
        g.fight.actors[2].start(Hurt);
        g.fight.actors[2].duration = 1.;
        g.fight.press(Command::Grab);
        frames(&mut g, &a, 21);
        assert_eq!(g.fight.actors[1].action, Tossed);
        assert!(g
            .scene
            .objects
            .iter()
            .any(|o| o.alt > 14. && o.def == a.def("oni_tossed").unwrap()));
        frames(&mut g, &a, 29);
        assert!(g.fight.hold.is_none());
        assert_eq!(g.fight.actors[1].action, GettingUp);
        assert_eq!(g.fight.actors[1].hp, 32);
        assert_eq!(g.fight.actors[2].hp, 55);
        for kind in ["dust", "ripple"] {
            assert!(g
                .scene
                .effects
                .particles
                .iter()
                .any(|p| p.kind == a.sprites.sheet(kind).unwrap()));
        }
        assert!(g
            .scene
            .effects
            .particles
            .iter()
            .any(|p| p.kind == a.sprites.sheet("blood").unwrap()));
        g.visit(1);
        g.fight.actors[1].pos = add(g.pos, [-28., 0.]);
        g.fight.press(Command::Grab);
        for _ in 0..50 {
            let (sin, cos) = g.views[1][0].sin_cos();
            g.tick(&a, [-sin, cos], false, 1. / 60.);
        }
        assert!(g.fight.actors[1].pos[1] > g.pos[1] + 50.);
    }
    #[test]
    fn parry_block_dodge_and_damage() {
        let (a, mut g) = setup();
        for cmd in [Some(Command::Guard), Some(Command::Dodge), None] {
            g.visit(0);
            let e = &mut g.fight.actors[1];
            e.pos = add(g.pos, [-24., 0.]);
            e.dir = [1., 0.];
            e.start(Hook);
            e.time = 0.11;
            g.fight.active = true;
            if let Some(c) = cmd {
                g.fight.press(c)
            }
            frames(&mut g, &a, 8);
            assert_eq!(g.fight.actors[0].hp, if cmd.is_some() { 100 } else { 80 });
            assert_eq!(
                g.fight.actors[1].hp,
                if cmd == Some(Command::Guard) { 70 } else { 80 }
            );
        }
        g.visit(0);
        g.fight.guard = true;
        g.fight.press(Command::Guard);
        frames(&mut g, &a, 84);
        assert_eq!(g.fight.actors[0].hp, 100);
        assert_eq!(g.fight.actors[1].hp, 80);
    }
}
