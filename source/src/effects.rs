//! Particles: short-lived effect sprites moved on the CPU. Game code calls `burst` (or keeps an `Emitter` going)
//! and forgets about them; `update` moves, ages and drops them, and `Scene::emit_sprites` draws the live ones.
//!
//! A particle has a place on the ground, a height above it, and a speed in all three. Gravity pulls the height
//! down, drag slows it, and it shows its sheet's first animation once over its life (or round and round, when the
//! animation loops). A kind of effect is simply the index of its sprite sheet.

use crate::sprites::SpriteSet;
use std::f32::consts::PI;

/// How the particles of one burst are thrown. Pairs are a range: each particle picks a value between the two.
#[derive(Clone, Copy)]
pub struct Burst {
    /// Direction along the ground the burst is thrown in (any length) and how far either side of it particles
    /// may go, in radians: `PI` is all round.
    pub dir: [f32; 2],
    pub cone: f32,
    /// Px a second along the ground.
    pub speed: [f32; 2],
    /// Px a second upward.
    pub up: [f32; 2],
    /// Px a second, every second, pulling the height down.
    pub gravity: f32,
    /// How fast it slows: speed falls to 1/e in `1 / drag` seconds. 0 for none.
    pub drag: f32,
    /// Seconds it lives.
    pub life: [f32; 2],
    /// Scale when born and when it dies.
    pub size: [f32; 2],
    /// Turn on screen when born, in radians, and how far either side of that a particle may start.
    pub angle: f32,
    pub angle_spread: f32,
    /// Radians a second it turns, either way.
    pub spin: [f32; 2],
    /// The share of its life, at the end, over which it fades out. 0 keeps it solid until it goes.
    pub fade: f32,
    /// Share of its falling speed kept when it hits the ground; 0 makes it stay where it lands.
    pub bounce: f32,
    /// Px around the burst's place that particles may start from.
    pub scatter: f32,
    /// Multiplies the sheet's colour and opacity.
    pub tint: [u8; 4],
    /// 0..1 toward white.
    pub flash: f32,
}

impl Default for Burst {
    fn default() -> Self {
        Burst {
            dir: [0.0, 1.0],
            cone: PI,
            speed: [10.0, 40.0],
            up: [10.0, 40.0],
            gravity: 120.0,
            drag: 1.0,
            life: [0.4, 0.8],
            size: [1.0, 1.0],
            angle: 0.0,
            angle_spread: 0.0,
            spin: [0.0, 0.0],
            fade: 0.3,
            bounce: 0.0,
            scatter: 0.0,
            tint: [255; 4],
            flash: 0.0,
        }
    }
}

impl Burst {
    /// A starting point for each effect in the art contract, by sheet id. Anything else gets the default.
    pub fn preset(id: &str) -> Burst {
        let d = Burst::default();
        match id {
            // one arc that stays where it was swung: set `angle` to aim it
            "slash" => Burst { speed: [0.0, 0.0], up: [0.0, 0.0], gravity: 0.0, life: [0.3, 0.3], fade: 0.4, ..d },
            "hit" => Burst { speed: [0.0, 0.0], up: [0.0, 0.0], gravity: 0.0, life: [0.25, 0.25], fade: 0.3, angle_spread: PI, ..d },
            "spark" => Burst { speed: [30.0, 110.0], up: [20.0, 90.0], gravity: 260.0, drag: 1.5, life: [0.25, 0.6], bounce: 0.4, fade: 0.5, ..d },
            "dust" => Burst { speed: [4.0, 22.0], up: [3.0, 14.0], gravity: 0.0, drag: 3.0, life: [0.4, 0.8], size: [0.8, 1.5], scatter: 3.0, fade: 0.6, ..d },
            "petal" => Burst { speed: [6.0, 26.0], up: [10.0, 40.0], gravity: 45.0, drag: 1.2, life: [1.5, 3.0], angle_spread: PI, spin: [1.0, 4.0], scatter: 6.0, fade: 0.25, ..d },
            "blood" => Burst { speed: [15.0, 70.0], up: [30.0, 90.0], gravity: 300.0, drag: 0.5, life: [0.5, 1.0], fade: 0.3, ..d },
            _ => d,
        }
    }
}

/// Something that keeps throwing particles: a torch, falling petals, dust under a runner.
pub struct Emitter {
    pub kind: usize,
    pub pos: [f32; 2],
    pub height: f32,
    /// Particles a second.
    pub rate: f32,
    /// Seconds left; `f32::INFINITY` never stops. It is removed when this runs out.
    pub left: f32,
    pub shape: Burst,
    /// The part of a particle owed from earlier frames.
    pub owed: f32,
}

pub struct Particle {
    /// Sprite sheet.
    pub kind: usize,
    pub pos: [f32; 2],
    pub height: f32,
    /// Px a second along the world's x and y, and upward.
    pub vel: [f32; 3],
    pub age: f32,
    pub life: f32,
    pub angle: f32,
    pub spin: f32,
    gravity: f32,
    drag: f32,
    bounce: f32,
    size: [f32; 2],
    fade: f32,
    pub tint: [u8; 4],
    pub flash: f32,
}

impl Particle {
    /// Scale now.
    pub fn scale(&self) -> f32 {
        self.size[0] + (self.size[1] - self.size[0]) * (self.age / self.life).min(1.0)
    }
    /// Opacity now, 0..1, before the tint's.
    pub fn alpha(&self) -> f32 {
        let left = 1.0 - self.age / self.life;
        if self.fade > 0.0 { (left / self.fade).clamp(0.0, 1.0) } else { 1.0 }
    }
}

pub struct Effects {
    pub particles: Vec<Particle>,
    pub emitters: Vec<Emitter>,
    /// No more than this many particles live at once; a burst that would go over is cut short.
    pub max: usize,
    /// `Burst::preset` of every sheet, by sheet index.
    presets: Vec<Burst>,
    seed: u64,
}

impl Default for Effects {
    fn default() -> Self {
        Effects { particles: Vec::new(), emitters: Vec::new(), max: 8192, presets: Vec::new(), seed: 0x9E37_79B9_7F4A_7C15 }
    }
}

impl Effects {
    pub fn new(sprites: &SpriteSet) -> Effects {
        Effects { presets: sprites.sheets.iter().map(|s| Burst::preset(&s.id)).collect(), ..Default::default() }
    }

    /// The preset for a kind, to change a field or two before `burst_with`.
    pub fn preset(&self, kind: usize) -> Burst {
        self.presets.get(kind).copied().unwrap_or_default()
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }

    fn between(&mut self, range: [f32; 2]) -> f32 {
        range[0] + (range[1] - range[0]) * self.random()
    }

    /// Throws `count` particles of `kind` (a sprite sheet index, from `SpriteSet::sheet`) from `pos` on the ground,
    /// `height` px up, the way that kind's preset says.
    pub fn burst(&mut self, kind: usize, pos: [f32; 2], height: f32, count: usize) {
        let shape = self.preset(kind);
        self.burst_with(kind, pos, height, count, &shape);
    }

    pub fn burst_with(&mut self, kind: usize, pos: [f32; 2], height: f32, count: usize, shape: &Burst) {
        let toward = shape.dir[1].atan2(shape.dir[0]);
        for _ in 0..count {
            if self.particles.len() >= self.max {
                break;
            }
            let a = toward + (self.random() * 2.0 - 1.0) * shape.cone;
            let speed = self.between(shape.speed);
            let (sa, sr) = (self.random() * 2.0 * PI, self.random().sqrt() * shape.scatter);
            let spin = self.between(shape.spin) * if self.random() < 0.5 { -1.0 } else { 1.0 };
            let p = Particle {
                kind,
                pos: [pos[0] + sa.cos() * sr, pos[1] + sa.sin() * sr],
                height: height.max(0.0),
                vel: [a.cos() * speed, a.sin() * speed, self.between(shape.up)],
                age: 0.0,
                life: self.between(shape.life).max(1e-3),
                angle: shape.angle + (self.random() * 2.0 - 1.0) * shape.angle_spread,
                spin,
                gravity: shape.gravity,
                drag: shape.drag,
                bounce: shape.bounce,
                size: shape.size,
                fade: shape.fade,
                tint: shape.tint,
                flash: shape.flash,
            };
            self.particles.push(p);
        }
    }

    pub fn update(&mut self, dt: f32) {
        // emitters first, so what they throw this frame moves with the rest
        let mut emitters = std::mem::take(&mut self.emitters);
        for e in &mut emitters {
            e.owed += e.rate * dt.min(e.left);
            e.left -= dt;
            let n = e.owed.floor();
            e.owed -= n;
            self.burst_with(e.kind, e.pos, e.height, n as usize, &e.shape);
        }
        emitters.retain(|e| e.left > 0.0);
        self.emitters = emitters;

        for p in &mut self.particles {
            p.age += dt;
            let keep = (-p.drag * dt).exp();
            p.vel[2] -= p.gravity * dt;
            for v in &mut p.vel {
                *v *= keep;
            }
            p.pos[0] += p.vel[0] * dt;
            p.pos[1] += p.vel[1] * dt;
            p.height += p.vel[2] * dt;
            p.angle += p.spin * dt;
            if p.height < 0.0 {
                // landed: bounce with what is left of the fall, or stay put
                p.height = 0.0;
                p.vel[2] = -p.vel[2] * p.bounce;
                let grip = if p.bounce > 0.0 { 0.6 } else { 0.0 };
                p.vel[0] *= grip;
                p.vel[1] *= grip;
                if p.bounce == 0.0 {
                    p.spin = 0.0;
                    p.gravity = 0.0;
                }
            }
        }
        self.particles.retain(|p| p.age < p.life);
    }
}
