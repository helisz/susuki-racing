//! Pictures of what an object can be besides solid and upright: see-through, tinted, tilted, and run at its own speed.
//! Not a game: scenes to look at, and to check a change to how stacks are drawn.
//!
//!   cargo run --release --example stacks -- --bench --frames 2 --size 640x360 --shot out/see-through.png
//!   cargo run --release --example stacks -- --bench --frames 2 --size 960x400 --scene roll-lantern@1.5 --shot out/roll.png
//!   cargo run --release --example stacks -- --bench --frames 2 --size 960x400 --scene pitch-pine --shot out/pitch.png
//!
//! Without --bench it opens a window on the same scene.

use std::f32::consts::{PI, TAU};
use susuki::app::{self, Args, Setup};
use susuki::assets::Assets;
use susuki::effects::{Effects, Emitter};
use susuki::scene::{tilt_lift, Light, Meadow, Motion, Object, Scene, Sprite};

const HELP: &str = "\
stacks [options]

  --scene NAME      see-through (default): half see-through objects in front of and behind solid ones, a row of
                    lanterns from solid to nearly gone, tinted ghosts, and a see-through character
                    all-solid: the same scene with nothing see-through or tinted, to time what those cost
                    roll-ID, pitch-ID: the object ID thirteen times, tilted from 0 to 360 degrees in steps of 30
                    and resting on the ground, with an upright one behind and in front of each
                    tumble-ID: the same, turning about its middle in the air, rolled and pitched at once
                    fall-ID: one that falls over and gets up again, to film (--video) or to watch
                    speed-ID: the object four times, running at speeds 1, 0.5, 0 and -1
                    mixed: tilted and see-through at once, tilted with a scale, a flash and a tint, tilted things
                    through each other, and tilted moving parts
";

/// Grass at noon, so that what is see-through has something to be seen against. The yard and path are far away.
fn on_grass(mut scene: Scene) -> Scene {
    scene.meadow = Some(Meadow { yard: [-4000.0, -4000.0], yard_r: 10.0, swing: 0.0, swing_len: 100.0, half: 4.0, stream: None });
    scene.day = Some(0.5);
    scene.wind.strength = 0.0;
    scene
}

fn find(assets: &Assets, id: &str) -> Result<usize, String> {
    assets.def(id).ok_or_else(|| format!("there is no object called {id}"))
}

fn see_through(assets: &Assets) -> Result<Scene, String> {
    let d = |id: &str| find(assets, id);
    let at = |def: usize, x: f32, y: f32| Object { def, pos: [x, y], ..Object::default() };
    let mut objects = vec![
        // solid things at the back, a half see-through maple in front of them, a solid lantern in front of that
        at(d("apartment")?, 70.0, 80.0),
        at(d("pine@1.8")?, 120.0, 86.0),
        at(d("shrine@2")?, 200.0, 90.0),
        Object { opacity: 0.5, ..at(d("maple@2.2")?, 110.0, 130.0) },
        Object { opacity: 0.5, ..at(d("torii@2")?, 205.0, 150.0) },
        at(d("lantern@1.5")?, 92.0, 150.0),
        at(d("rock@2")?, 232.0, 158.0),
        // a tall stack, 56 slices that lie over one another on screen, at half: it must be evenly see-through
        at(d("fence@1.5")?, 330.0, 120.0),
        at(d("fence@1.5")?, 378.0, 120.0),
        at(d("rock@1.4")?, 352.0, 112.0),
        Object { opacity: 0.5, ..at(d("apartment")?, 352.0, 150.0) },
        // two see-through things over each other: the nearer one is seen
        Object { opacity: 0.6, tint: [120, 200, 255], ..at(d("pine@1.8")?, 450.0, 110.0) },
        Object { opacity: 0.6, tint: [255, 170, 120], ..at(d("maple@1.8")?, 476.0, 150.0) },
        // tinted and solid
        Object { tint: [255, 120, 120], ..at(d("car")?, 540.0, 110.0) },
        Object { tint: [120, 255, 140], turn: 1.0, ..at(d("car")?, 575.0, 150.0) },
    ];
    // from solid to nearly gone
    for (n, opacity) in [1.0, 0.8, 0.6, 0.4, 0.2].into_iter().enumerate() {
        objects.push(Object { opacity, ..at(d("lantern@1.5")?, 60.0 + n as f32 * 44.0, 290.0) });
        objects.push(Object { opacity, turn: 0.4, ..at(d("car")?, 300.0 + n as f32 * 44.0, 290.0) });
    }
    // a ghost walking through a fence, and a see-through gunship in the air over a solid car
    objects.push(at(d("fence@1.5")?, 540.0, 250.0));
    objects.push(Object { opacity: 0.45, tint: [150, 220, 255], ..at(d("walker")?, 540.0, 250.0) });
    objects.push(at(d("car")?, 300.0, 215.0));
    objects.push(Object { opacity: 0.5, alt: 40.0, ..at(d("gunship")?, 300.0, 230.0) });
    for o in &mut objects {
        o.pos = [o.pos[0] + EDGE, o.pos[1] + EDGE];
    }
    let mut scene = Scene::new(objects, [640.0 + EDGE * 2.0, 480.0 + EDGE * 2.0], None, Effects::new(&assets.sprites));
    scene.focus = [320.0 + EDGE, 190.0 + EDGE];
    // by night (--day 0) a light on the row of lanterns, and sparks behind and in front of the see-through gunship
    scene.lights.push(Light { pos: [EDGE + 150.0, EDGE + 285.0], radius: 120.0, colour: [1.0, 0.85, 0.6], strength: 1.0 });
    if let Some(spark) = assets.sprites.sheet("spark") {
        for (x, y) in [(300.0, 200.0), (330.0, 262.0)] {
            let shape = scene.effects.preset(spark);
            scene.effects.emitters.push(Emitter { kind: spark, pos: [EDGE + x, EDGE + y], height: 14.0, rate: 40.0, left: f32::INFINITY, shape, owed: 0.0 });
        }
    }
    // characters, if the assets have any: solid, half and a quarter there, one of them behind a solid lantern
    if let Some(sheet) = assets.sprites.sheet("swordsman") {
        let idle = assets.sprites.sheets[sheet].anim("idle").unwrap_or(0);
        for (n, a) in [255u8, 128, 64].into_iter().enumerate() {
            scene.sprites.push(Sprite { tint: [255, 255, 255, a], ..Sprite::new(sheet, idle, [EDGE + 420.0 + n as f32 * 30.0, EDGE + 240.0], 0.0) });
        }
        scene.sprites.push(Sprite { tint: [160, 220, 255, 128], ..Sprite::new(sheet, idle, [EDGE + 92.0, EDGE + 142.0], 0.0) });
    }
    Ok(scene)
}

/// Grass round the strips, so that the wood past the world's edge stays out of the picture.
const EDGE: f32 = 400.0;

/// Thirteen of one object in two rows, each tilted 30 degrees further than the last.
fn strip(assets: &Assets, id: &str, how: &str) -> Result<Scene, String> {
    let def = find(assets, id)?;
    let d = &assets.defs[def];
    let (lantern, rock) = (find(assets, "lantern")?, find(assets, "rock")?);
    let cell = [d.radius * 2.0 + d.top as f32 * 1.6 + 16.0, d.radius * 2.0 + d.top as f32 * 1.4 + 40.0];
    let mut objects = Vec::new();
    for n in 0..13 {
        let a = n as f32 * 30f32.to_radians();
        let pos = [EDGE + (n % 7) as f32 * cell[0] + cell[0] * 0.5, EDGE + (n / 7) as f32 * cell[1] + cell[1] * 0.6];
        let mut o = Object { def, pos, ..Object::default() };
        match how {
            "roll" => o.roll = a,
            "pitch" => o.pitch = a,
            // nothing to see: for comparing how an upright object is drawn with how one tilted by next to nothing is
            "upright" => o.turn = a,
            "nearly" => (o.turn, o.roll) = (a, 1e-4),
            // solid to the last bit, but not 1: drawn by the other pipeline, and the picture must be the same
            "solid" => (o.turn, o.opacity) = (a, 0.999),
            _ => {
                // about its middle, off the ground, both at once
                (o.roll, o.pitch, o.turn) = (a, a * 0.5, 0.6);
                o.tilt_at = d.top as f32 * 0.5;
            }
        }
        o.alt = tilt_lift(d, o.pitch, o.roll, o.tilt_at, 1.0) + if how == "tumble" { 6.0 } else { 0.0 };
        objects.push(o);
        // upright neighbours: a lantern behind it, a rock in front
        objects.push(Object { def: lantern, pos: [pos[0] - 6.0, pos[1] - d.radius * 0.7], ..Object::default() });
        objects.push(Object { def: rock, pos: [pos[0] + 8.0, pos[1] + d.radius * 0.7], ..Object::default() });
    }
    let world = [cell[0] * 7.0 + EDGE * 2.0, cell[1] * 2.0 + EDGE * 2.0];
    let mut scene = Scene::new(objects, world, None, Effects::new(&assets.sprites));
    scene.focus = [world[0] * 0.5, world[1] * 0.5 - d.top as f32 * 0.3];
    Ok(scene)
}

/// One object that falls over, lies, and gets up again, every four seconds: `Motion::Free`, tilted by `Fall` below.
fn fall(assets: &Assets, id: &str) -> Result<Setup, String> {
    let def = find(assets, id)?;
    let d = &assets.defs[def];
    let mut objects = vec![Object { def, pos: [EDGE, EDGE], motion: Motion::Free, ..Object::default() }];
    objects.push(Object { def: find(assets, "lantern")?, pos: [EDGE + d.top as f32 * 0.8, EDGE + 6.0], ..Object::default() });
    objects.push(Object { def: find(assets, "rock")?, pos: [EDGE - 40.0, EDGE + 30.0], ..Object::default() });
    let mut scene = Scene::new(objects, [EDGE * 2.0, EDGE * 2.0], None, Effects::new(&assets.sprites));
    scene.focus = [EDGE + 20.0, EDGE - 10.0];
    Ok(Setup { play: Some(Box::new(Fall)), ..Setup::new(on_grass(scene)) })
}

struct Fall;

impl Fall {
    fn step(&self, scene: &mut Scene, assets: &Assets) {
        // 0..1 over a second and a half, held, and back
        let t = scene.time.rem_euclid(4.0);
        let down = (if t < 2.0 { t / 1.5 } else { (4.0 - t) / 1.5 }).clamp(0.0, 1.0);
        let o = &mut scene.objects[0];
        // never exactly upright: an upright object is drawn as flat slices and a tilted one as slabs, whose walls look
        // a little different, so going between the two would show as a jump
        o.roll = 1e-4 + down * down * PI * 0.5;
        o.alt = tilt_lift(&assets.defs[o.def], o.pitch, o.roll, o.tilt_at, o.scale);
    }
}

impl app::Play for Fall {
    fn update(&mut self, scene: &mut Scene, assets: &Assets, _keys: &app::Keys, _cam_angle: f32, _dt: f32) {
        self.step(scene, assets);
    }
    fn auto(&mut self, scene: &mut Scene, assets: &Assets, _cam_angle: f32, _dt: f32) {
        self.step(scene, assets);
    }
    fn done(&self) -> bool {
        false
    }
    fn report(&self, _cut: bool) -> bool {
        true
    }
    fn focus(&self) -> [f32; 2] {
        [EDGE + 20.0, EDGE - 10.0]
    }
}

/// The awkward mixtures: tilted and see-through at once, tilted with `Object::scale`, a tilted flash, tilted objects
/// through each other and through upright ones, two see-through things tilted over each other, and a walker and a
/// gunship (parts, a bob, blinking lamps) tilted under a tilted see-through apartment.
fn mixed(assets: &Assets) -> Result<Scene, String> {
    let d = |id: &str| find(assets, id);
    let rest = |mut o: Object| {
        o.alt += tilt_lift(&assets.defs[o.def], o.pitch, o.roll, o.tilt_at, o.scale);
        o
    };
    let at = |def: usize, x: f32, y: f32| Object { def, pos: [EDGE + x, EDGE + y], ..Object::default() };
    let objects = vec![
        // a ghost of a pine lying over a solid fence and under a solid lantern
        at(d("fence@1.5")?, 70.0, 70.0),
        rest(Object { roll: 1.4, opacity: 0.5, ..at(d("pine@1.8")?, 30.0, 70.0) }),
        at(d("lantern@1.5")?, 110.0, 90.0),
        // drawn larger and smaller by `scale`, and tilted
        rest(Object { roll: 0.9, pitch: 0.3, scale: 2.0, ..at(d("lantern")?, 210.0, 80.0) }),
        rest(Object { roll: -0.9, scale: 0.5, ..at(d("shrine@2")?, 290.0, 80.0) }),
        rest(Object { pitch: 2.2, scale: 1.5, turn: 0.7, ..at(d("car")?, 350.0, 80.0) }),
        // a flash on a tilted thing, and a tinted one
        rest(Object { roll: 0.6, flash: 0.7, ..at(d("car")?, 420.0, 70.0) }),
        rest(Object { roll: 2.0, tint: [120, 255, 140], turn: 1.0, ..at(d("car")?, 470.0, 70.0) }),
        // two tilted things through each other, and one through an upright apartment
        rest(Object { roll: 1.2, ..at(d("torii@2")?, 60.0, 200.0) }),
        rest(Object { pitch: -1.2, turn: 0.4, ..at(d("torii@2")?, 110.0, 230.0) }),
        at(d("apartment")?, 250.0, 200.0),
        rest(Object { roll: 1.1, ..at(d("pine@1.8")?, 200.0, 205.0) }),
        // two see-through things, both tilted, over each other
        rest(Object { roll: 0.8, opacity: 0.6, tint: [120, 200, 255], ..at(d("apartment")?, 340.0, 200.0) }),
        rest(Object { roll: -0.8, opacity: 0.6, tint: [255, 170, 120], ..at(d("apartment")?, 420.0, 205.0) }),
        // moving parts, a bob and blinking lamps on tilted things
        rest(Object { roll: 0.7, pitch: 0.4, ..at(d("walker")?, 520.0, 90.0) }),
        rest(Object { roll: 0.5, alt: 20.0, speed: 0.5, ..at(d("gunship")?, 560.0, 220.0) }),
    ];
    let mut scene = Scene::new(objects, [640.0 + EDGE * 2.0, 320.0 + EDGE * 2.0], None, Effects::new(&assets.sprites));
    scene.focus = [320.0 + EDGE, 140.0 + EDGE];
    scene.lights.push(Light { pos: [EDGE + 230.0, EDGE + 120.0], radius: 140.0, colour: [1.0, 0.85, 0.6], strength: 1.0 });
    Ok(scene)
}

fn speeds(assets: &Assets, id: &str) -> Result<Scene, String> {
    let def = find(assets, id)?;
    let r = assets.defs[def].radius * 2.0 + 12.0;
    let objects = [1.0, 0.5, 0.0, -1.0].into_iter().enumerate().map(|(n, speed)| Object { def, pos: [r * (n as f32 + 0.5), r], speed, turn: TAU * 0.1, ..Object::default() }).collect();
    Ok(Scene::new(objects, [r * 4.0, r * 2.0], None, Effects::new(&assets.sprites)))
}

fn make(args: &Args, assets: &Assets) -> Result<Setup, String> {
    build(args.scene.as_deref().unwrap_or("see-through"), assets)
}

/// The scene called `name`. Public for examples/lab, the browser test page, which shows these scenes too.
pub fn build(name: &str, assets: &Assets) -> Result<Setup, String> {
    let scene = match name.split_once('-') {
        _ if name == "see-through" => see_through(assets)?,
        _ if name == "all-solid" => {
            let mut scene = see_through(assets)?;
            scene.objects.iter_mut().for_each(|o| (o.opacity, o.tint) = (1.0, [255; 3]));
            scene.sprites.iter_mut().for_each(|s| s.tint[3] = 255);
            scene
        }
        _ if name == "mixed" => mixed(assets)?,
        Some((how @ ("roll" | "pitch" | "tumble" | "upright" | "nearly" | "solid"), id)) => strip(assets, id, how)?,
        Some(("fall", id)) => return fall(assets, id),
        Some(("speed", id)) => speeds(assets, id)?,
        _ => return Err(format!("unknown scene {name}: there are see-through, all-solid, mixed, roll-ID, pitch-ID, tumble-ID, fall-ID and speed-ID")),
    };
    Ok(Setup::new(on_grass(scene)))
}

fn main() {
    let help = format!("{HELP}{}", app::OPTIONS);
    app::main("stacks", &help, &|_| false, &make);
}
