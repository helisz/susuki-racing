use super::*;

#[derive(Clone, Copy)]
pub struct Fx {
    pub spark: usize,
    pub blood: usize,
    pub dust: usize,
    pub ripple: usize,
    pub contact: usize,
    pub parry: usize,
    pub sweep: usize,
    pub disc: usize,
    pub yaw: f32,
}

impl Fx {
    pub fn new(a: &Assets) -> Self {
        let sheet = |id: &str| a.sprites.sheet(id).unwrap();
        Self {
            spark: sheet("spark"),
            blood: sheet("blood"),
            dust: sheet("dust"),
            ripple: sheet("ripple"),
            contact: sheet("contact"),
            parry: sheet("deflection"),
            sweep: sheet("sweep"),
            disc: sheet("disc"),
            yaw: 0.,
        }
    }
    pub fn flash(self, s: &mut Scene, id: usize, p: V, z: f32, scale: f32, life: f32, angle: f32) {
        let shape = Burst {
            speed: [0.; 2],
            up: [0.; 2],
            gravity: 0.,
            life: [life; 2],
            size: [scale; 2],
            angle,
            fade: 0.26,
            ..Burst::default()
        };
        s.effects.burst_with(id, p, z, 1, &shape);
    }
    pub fn puff(self, s: &mut Scene, p: V, dir: V, heavy: bool) {
        let dust = Burst {
            dir,
            cone: 1.04,
            speed: [40., 106.],
            up: [6., 30.],
            drag: 4.,
            gravity: 9.,
            size: [0.33, if heavy { 1.6 } else { 1. }],
            life: [0.22, 0.44],
            scatter: 3.,
            tint: [240, 212, 182, 155],
            spin: [0.3, 1.3],
            ..Burst::preset("dust")
        };
        s.effects
            .burst_with(self.dust, p, 14., if heavy { 5 } else { 3 }, &dust);
    }
    pub fn landing(self, s: &mut Scene, p: V) {
        self.flash(s, self.ripple, p, 1., 1., 0.38, 0.);
        for side in [-1., 1.] {
            let dust = Burst {
                dir: [side * self.yaw.cos(), -side * self.yaw.sin()],
                cone: 0.7,
                speed: [64., 149.],
                up: [13., 39.],
                drag: 3.85,
                gravity: 8.,
                size: [0.48, 1.64],
                life: [0.39, 0.78],
                scatter: 4.,
                spin: [0.35, 1.8],
                tint: [210, 219, 232, 181],
                ..Burst::preset("dust")
            };
            s.effects.burst_with(self.dust, p, 2., 7, &dust);
        }
        let spray = Burst {
            speed: [45., 101.],
            up: [37., 93.],
            gravity: 395.,
            life: [0.16, 0.41],
            size: [0.8, 0.24],
            tint: [116, 209, 255, 194],
            ..Burst::default()
        };
        s.effects.burst_with(self.spark, p, 1., 23, &spray);
    }
}

pub struct Disc {
    pub pos: V,
    pub dir: V,
    pub age: f32,
    pub hit: [bool; COUNT],
}

impl Fight {
    pub(super) fn cue(&mut self, name: &'static str) {
        if !self.cues.contains(&name) {
            self.cues.push(name);
        }
    }

    pub(super) fn launch(&mut self, w: &World, dir: V) {
        if self.disc.is_some() || self.recharge > 0. {
            return;
        }
        let h = self.actors[0];
        let aim = self.actors[1..]
            .iter()
            .filter(|e| e.hp > 0 && clear(w, h.pos, e.pos))
            .map(|e| sub(e.pos, h.pos))
            .filter(|&v| len(v) < 208. && (len(dir) < 0.01 || dot(unit(v), dir) > 0.42))
            .min_by(|&a, &b| {
                (len(a) - dot(unit(a), dir) * 100.).total_cmp(&(len(b) - dot(unit(b), dir) * 100.))
            });
        let v = unit(aim.unwrap_or(if len(dir) > 0. { dir } else { h.dir }));
        self.actors[0].dir = v;
        self.actors[0].start(Cast);
        self.disc = Some(Disc {
            pos: h.pos,
            dir: v,
            age: -0.105,
            hit: [false; COUNT],
        });
        self.recharge = 1.38;
        self.cue("disc");
    }

    pub(super) fn fly(&mut self, w: &World, s: &mut Scene, fx: Fx, dt: f32) {
        self.recharge = (self.recharge - dt).max(0.);
        let Some(mut d) = self.disc.take() else {
            return;
        };
        d.age += dt;
        let h = self.actors[0];
        if d.age < 0. {
            if h.action == Cast {
                d.pos = h.pos;
                self.disc = Some(d);
            }
            return;
        }
        let back = sub(h.pos, d.pos);
        let returning = d.age > 0.46;
        if d.age > 1.17 || (returning && len(back) < 9.) {
            return;
        }
        let v = if returning { unit(back) } else { d.dir };
        let next = add(d.pos, mul(v, dt * if returning { 525. } else { 422. }));
        if !returning && (!safe(next) || w.depth(next, 2., [12., 23.]) > 0.01) {
            d.age = 0.47;
        } else {
            d.pos = next;
        }
        for j in 1..COUNT {
            let e = self.actors[j];
            if d.hit[j]
                || e.hp == 0
                || matches!(e.action, Tossed | GettingUp)
                || len(sub(e.pos, d.pos)) > 15.
                || !clear(w, d.pos, e.pos)
            {
                continue;
            }
            d.hit[j] = true;
            self.actors[j].damage(36, v, 118.);
            self.streak += 1;
            self.streak_time = 1.35;
            self.cue("cross");
            fx.flash(s, fx.contact, d.pos, 17., 0.76, 0.15, 0.);
            fx.puff(s, e.pos, v, false);
        }
        self.disc = Some(d);
    }
}
