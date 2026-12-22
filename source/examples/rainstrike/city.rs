use crate::combat::COUNT;
use std::f32::consts::{FRAC_PI_2, TAU};
use susuki::{
    assets::Assets,
    collide::World,
    effects::{Burst, Effects},
    scene::{Light, Motion, Object, Pusher, Scene, Sky, Weather},
};
pub type V = [f32; 2];
pub const BLOCKS: [V; 6] = [
    [500., 500.],
    [1100., 500.],
    [1700., 500.],
    [1700., 1020.],
    [1100., 1020.],
    [500., 1020.],
];
const HEADS: [V; 6] = [
    [-0.19, 31.],
    [0.28, 37.],
    [-0.37, 29.],
    [0.16, 35.],
    [-0.31, 39.],
    [0.29, 32.],
];
const NEON: [[f32; 3]; 6] = [
    [0.33, 0.88, 1.],
    [1., 0.46, 0.24],
    [0.35, 0.7, 1.],
    [1., 0.25, 0.62],
    [0.23, 1., 0.68],
    [1., 0.63, 0.26],
];
fn offset(a: V, x: f32, y: f32) -> V {
    [a[0] + x, a[1] + y]
}
fn distance(a: V, b: V) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn pad(i: usize) -> V {
    offset(BLOCKS[i], 70., -46.)
}
pub(crate) fn safe([x, y]: V) -> bool {
    BLOCKS
        .iter()
        .any(|&[a, b]| (x - a).abs() < 241. && (y - b).abs() < 189.)
        || ((500.0..=1700.).contains(&x) && [500., 1020.].iter().any(|a| (y - a).abs() < 44.))
        || ((500.0..=1020.).contains(&y)
            && [500., 1100., 1700.].iter().any(|a| (x - a).abs() < 44.))
}
fn put(s: &mut Scene, a: &Assets, id: &str, pos: V, turn: f32) -> usize {
    let index = s.objects.len();
    s.objects.push(Object {
        def: a.def(id).unwrap(),
        pos,
        turn,
        paint: 0,
        alt: 0.,
        phase: index as f32 * 0.17,
        motion: Motion::Still,
        sway: None,
        solid: None,
        flash: 0.,
        scale: 1.,
        ..Object::default()
    });
    index
}
fn light(s: &mut Scene, pos: V, colour: [f32; 3], radius: f32) {
    s.lights.push(Light {
        pos,
        colour,
        radius,
        strength: 1.,
    });
}
fn build(s: &mut Scene, a: &Assets, i: usize) {
    let center = BLOCKS[i];
    let at = |x, y| offset(center, x, y);
    let obj = |s: &mut Scene, id: &str, x, y| put(s, a, id, at(x, y), 0.);
    let tint = NEON[i];
    // Walkable aprons, service rails and paired bridge lamps.
    for sign in [-1., 1.] {
        for j in [76., 116., 156., 196.] {
            for side in [-1., 1.] {
                obj(s, "guard", side * j, sign * 193.);
                if j < 196. {
                    put(s, a, "guard", at(sign * 245., side * j), FRAC_PI_2);
                }
            }
        }
        for x in [-218., 218.] {
            obj(s, "lamp", x, sign * 168.);
            light(s, at(x, sign * 162.), [1., 0.67, 0.32], 100.);
        }
        for j in [-1., 1.] {
            obj(s, "post", sign * 233., j * 54.);
            obj(s, "post", sign * 54., j * 180.);
            obj(s, "grate", sign * 134., j * 45.);
        }
        obj(s, "bench", sign * 120., 149.);
        let k = obj(s, if sign < 0. { "local" } else { "visitor" }, 0., 0.);
        let y = if i == 3 { 148. } else { 125. };
        s.objects[k].motion = Motion::Pace {
            a: at(sign * 34., y),
            b: at(sign * 201., y),
            speed: 26. + sign * 4.,
            offset: (i as f32 * 0.18 + sign * 0.24).rem_euclid(2.),
        };
    }
    obj(s, "console", 70., -46.);
    light(s, pad(i), [0.4, 1., 0.85], 87.);
    for x in [-149., 0., 149.] {
        light(s, at(x, -86.), tint, 166.)
    }
    match i {
        0 => {
            for j in -7..=13 {
                obj(s, "rail", j as f32 * 80., -225.);
            }
            for x in [-165., 147.] {
                obj(s, if x < 0. { "shop" } else { "booth" }, x, -89.);
                obj(s, "palm", x + 53., -65.);
                obj(s, "lamp", x - 55., -71.);
            }
            for x in [-182., 145.] {
                obj(s, "cargo", x, 86.);
                obj(s, "cargo", x + 33., 86.);
                let k = obj(s, "cargo", x + 13., 86.);
                s.objects[k].alt = 25.;
            }
        }
        1 => {
            for j in 0..4 {
                let x = j as f32 * 102. - 153.;
                obj(s, if j % 2 == 0 { "shop" } else { "booth" }, x, -135.);
                for d in [-18., 18.] {
                    obj(s, "seat", x + d, -86.);
                }
                obj(s, "lamp", x - 48., -100.);
            }
            for x in [-180., -84., 84., 180.] {
                obj(s, "table", x, 90.);
                for d in [-26., 26.] {
                    obj(s, "seat", x + d, 90.);
                }
                light(s, at(x, 90.), [1., 0.6, 0.33], 95.);
            }
        }
        2 => {
            for x in [-156., 144.] {
                obj(s, "mast", x, -144.);
                for j in 0..3 {
                    obj(s, "cargo", x - 32. + j as f32 * 34., -90.);
                }
                let k = obj(s, "cargo", x, -90.);
                s.objects[k].alt = 25.;
                obj(s, "booth", x, 91.);
            }
            for x in [-72., -20., 32., 84.] {
                obj(s, "post", x, -171.);
            }
        }
        3 => {
            for j in 0..11 {
                if j == 5 {
                    continue;
                }
                let x = j as f32 * 36. - 180.;
                obj(s, ["arc0", "arc1", "arc2"][j % 3], x, -111.);
                if j % 2 == 0 {
                    obj(s, "seat", x, -78.);
                }
            }
            for sign in [-1., 1.] {
                let k = obj(s, "hotel", sign * 177., 100.);
                s.objects[k].scale = 0.56;
                for j in 0..3 {
                    put(
                        s,
                        a,
                        "arc1",
                        at(sign * 82., 72. + j as f32 * 32.),
                        sign * FRAC_PI_2,
                    );
                }
                light(s, at(sign * 109., 107.), [0.62, 0.42, 1.], 155.);
            }
        }
        4 => {
            for x in [-180., -77., 77., 180.] {
                obj(s, "arch", x, -126.);
            }
            for sign in [-1., 1.] {
                for j in 0..4 {
                    let x = sign * (72. + j as f32 * 42.);
                    for y in [88., -63.] {
                        if y < 0. && j == 0 {
                            continue;
                        }
                        let k = obj(s, "palm", x, y);
                        s.objects[k].sway = Some(0.23);
                    }
                }
                light(s, at(sign * 125., 97.), tint, 155.);
            }
        }
        _ => {
            for sign in [-1., 1.] {
                obj(s, "mast", sign * 196., -119.);
                obj(s, "booth", sign * 179., 87.);
                for y in [-108., 93.] {
                    obj(s, "post", sign * 100., y);
                }
            }
            light(s, center, [0.84, 0.67, 0.3], 190.);
        }
    }
}
pub struct Game {
    pub scene: Scene,
    world: World,
    pub pos: V,
    pub zone: usize,
    pub views: [V; 6],
    pub paused: bool,
    pub fight: crate::combat::Fight,
    fighters: [[usize; COUNT]; 6],
    train: [usize; 3],
    ferry: usize,
    taxi: usize,
    pub until: [f32; 6],
    fx: crate::combat::Fx,
}
impl Game {
    pub fn new(a: &Assets) -> Self {
        let mut s = Scene::new(vec![], [2200., 1520.], None, Effects::new(&a.sprites));
        s.grade = Some(Sky {
            mul: [0.6, 0.69, 0.9],
            add: [3., 6., 14.],
            dark: 1.,
        });
        s.weather = Weather {
            rain: 0.44,
            fog: 0.085,
        };
        for i in 0..6 {
            build(&mut s, a, i);
        }
        // Waterfront tenements beyond the promenade, on both banks.
        for n in 0..22 {
            for y in [165., 1485.] {
                let k = put(
                    &mut s,
                    a,
                    if n % 4 == 0 { "hotel" } else { "tower" },
                    [160. + 87. * n as f32, y],
                    0.,
                );
                s.objects[k].scale = 0.67 + ((n * 13) % 6) as f32 * 0.062;
            }
        }
        for x in [142., 2058.] {
            for n in 0..10 {
                put(
                    &mut s,
                    a,
                    if n % 3 == 0 { "hotel" } else { "tower" },
                    [x, 350. + n as f32 * 93.],
                    FRAC_PI_2,
                );
            }
        }
        let pos = BLOCKS[0];
        let mut movable = |id: &str| {
            let k = put(&mut s, a, id, pos, 0.);
            s.objects[k].motion = Motion::Free;
            k
        };
        // Each pier has its own visible group, even when seen from the next bridge.
        let hero = movable("shin_ready");
        let fighters: [[usize; COUNT]; 6] = std::array::from_fn(|_| {
            std::array::from_fn(|i| if i == 0 { hero } else { movable("oni_ready") })
        });
        let train = std::array::from_fn(|_| movable("metro"));
        let ferry = movable("ferry");
        let taxi = movable("taxi");
        for _ in 0..COUNT {
            s.pushers.push(Pusher {
                pos,
                radius: 36.,
                strength: 1.,
            });
        }
        for (i, &center) in BLOCKS.iter().enumerate() {
            crate::combat::Fight::new(center).sync(a, &mut s, fighters[i]);
        }
        light(&mut s, pos, [1., 0.89, 0.67], 85.);
        let world = World::from_scene(a, &s, 1.);
        let mut game = Self {
            scene: s,
            world,
            pos,
            zone: 0,
            views: HEADS,
            paused: false,
            fighters,
            fight: crate::combat::Fight::new(pos),
            train,
            ferry,
            taxi,
            until: [0.; 6],
            fx: crate::combat::Fx::new(a),
        };
        game.tick(a, [0.; 2], false, 0.);
        game
    }
    pub fn visit(&mut self, i: usize) {
        self.zone = i;
        self.pos = BLOCKS[i];
        self.fight = crate::combat::Fight::new(self.pos);
    }
    pub fn camera(&self) -> V {
        let [cx, cy] = BLOCKS[self.zone];
        // Ease the framing toward the character near the exits.
        let dx = self.pos[0] - cx;
        let dy = self.pos[1] - cy;
        let [yaw, tilt] = self.views[self.zone];
        let radius = 137. - 33. * ((tilt - 44.) / 20.).clamp(0., 1.);
        let factor = (radius / dx.hypot(dy).max(1.)).min(1.);
        [
            self.pos[0] - dx * factor - yaw.sin() * 22.,
            self.pos[1] - dy * factor - yaw.cos() * 22.,
        ]
    }
    pub fn adjust(&mut self, angle: f32, pitch: f32) {
        let v = &mut self.views[self.zone];
        v[0] = (v[0] + angle).rem_euclid(TAU);
        v[1] = (v[1] + pitch).clamp(susuki::app::MIN_TILT, 90.);
    }
    pub fn reset(&mut self) {
        self.views[self.zone] = HEADS[self.zone];
    }
    pub fn near(&self) -> bool {
        distance(self.pos, pad(self.zone)) < 49.
    }
    pub fn interact(&mut self) -> bool {
        let i = self.zone;
        if !self.near() || self.paused || self.until[i] > self.scene.time {
            return false;
        }
        self.until[i] = self.scene.time + [4., 3., 3., 4., 6., 10.][i];
        self.scene.effects.burst(self.fx.spark, pad(i), 22., 23);
        true
    }
    pub fn tick(&mut self, a: &Assets, input: V, run: bool, dt: f32) {
        if self.paused {
            return;
        }
        let (sin, cos) = self.views[self.zone][0].sin_cos();
        let [x, y] = input;
        let dir = [x * cos + y * sin, -x * sin + y * cos];
        self.fx.yaw = self.views[self.zone][0];
        self.pos = self.fight.tick(
            &self.world,
            &mut self.scene,
            self.fx,
            self.pos,
            dir,
            run,
            dt,
        );
        for (i, &center) in BLOCKS.iter().enumerate() {
            if distance(self.pos, center) + 28. < distance(self.pos, BLOCKS[self.zone]) {
                self.zone = i;
                self.fight = crate::combat::Fight::new(center);
                self.fight.enter(self.pos);
            }
        }
        let s = &mut self.scene;
        s.lights.last_mut().unwrap().pos = self.pos;
        s.lights.last_mut().unwrap().radius = 109.;
        s.lights.last_mut().unwrap().strength = 1.6;
        let last = s.time;
        s.update(dt);
        self.fight.sync(a, s, self.fighters[self.zone]);
        for (i, ids) in self.fighters.iter().enumerate() {
            if i != self.zone {
                for &id in &ids[1..] {
                    s.objects[id].phase -= dt;
                }
            }
        }
        let t = s.time;
        for (j, &k) in self.train.iter().enumerate() {
            let car = &mut s.objects[k];
            car.pos = [
                1510. - (t * 91. + 1140.).rem_euclid(2010.) + 155. * j as f32,
                275.,
            ];
            car.alt = 9.;
        }
        s.objects[self.ferry].pos = [1280. + (t * 49. + 420.).rem_euclid(928.), 250.];
        let remain = self.until[5] - t;
        let cab = &mut s.objects[self.taxi];
        let u = (1. - remain.min(10. - remain) / 3.).clamp(0., 1.);
        cab.alt = 5. + u * 93. + (t * 3.).sin();
        cab.pos = [500. + if remain > 5. { -660. } else { 660. } * u * u, 1009.];
        if remain <= 0. {
            cab.pos = [(t * 110. + 166.).rem_euclid(2200.), 753.];
        }
        if (last * 12.) as i32 != (t * 12.) as i32 {
            for i in 0..6 {
                if self.until[i] <= t {
                    continue;
                }
                let [x, y] = BLOCKS[i];
                let pos = match i {
                    1 => [x + 51., y - 112.],
                    2 => [x, y - 163.],
                    3 => [x + 180. * (t * 4.).sin(), y - 94.],
                    4 => [x + 176. * (t * 2.).sin(), y - 72.],
                    5 => [x + 96. * (t * 4.).cos(), y + 96. * (t * 4.).sin()],
                    _ => pad(i),
                };
                let colour = NEON[i];
                let burst = Burst {
                    tint: [
                        (colour[0] * 255.) as u8,
                        (colour[1] * 255.) as u8,
                        (colour[2] * 255.) as u8,
                        220,
                    ],
                    speed: [4., 22.],
                    up: [12., 51.],
                    gravity: if i == 4 { 122. } else { 13. },
                    life: [0.4, 1.1],
                    ..Burst::default()
                };
                s.effects.burst_with(
                    self.fx.spark,
                    pos,
                    if i == 4 { 58. } else { 22. },
                    5,
                    &burst,
                );
            }
        }
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    #[test]
    fn walk_bridges_and_use_consoles() {
        let a = susuki::assets::load(&super::super::art(), None).unwrap();
        let mut game = Game::new(&a);
        for (i, center) in BLOCKS.iter().enumerate() {
            game.visit(i);
            assert!(game.world.depth(*center, 7., [1., 29.]) < 0.01);
            game.pos = offset(*center, 45., -36.);
            assert!(game.world.depth(game.pos, 7., [1., 29.]) < 0.01);
            assert!(game.interact());
            assert!(!game.interact());
            game.adjust(7., 100.);
            assert_eq!(game.views[i][1], 90.);
            game.adjust(-7., -100.);
            assert_eq!(game.views[i][1], susuki::app::MIN_TILT);
            game.reset();
            assert_eq!(game.views[i], HEADS[i]);
        }
        for (a0, b0) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 0), (1, 4)] {
            for (from, to) in [(a0, b0), (b0, a0)] {
                game.visit(from);
                let mut arrived = false;
                for _ in 0..270 {
                    let dx = BLOCKS[to][0] - game.pos[0];
                    let dy = BLOCKS[to][1] - game.pos[1];
                    if dx.hypot(dy) < 5. {
                        arrived = true;
                        break;
                    }
                    let (s, c) = game.views[game.zone][0].sin_cos();
                    game.tick(&a, [dx * c - dy * s, dx * s + dy * c], true, 1. / 60.);
                    assert!(safe(game.pos));
                }
                assert!(arrived, "bridge {from} -> {to} blocked at {:?}", game.pos);
            }
        }
    }
}
