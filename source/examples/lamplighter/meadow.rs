//! Plants the meadow: grass, trees, rocks, a small shrine, and the eight lanterns with their fires out.
//! Everything is placed by rule from a seed, as in examples/field/field.rs.

use std::f32::consts::TAU;
use susuki::assets::Assets;
use susuki::collide::{Collider, Shape, World};
use susuki::effects::Effects;
use susuki::scene::{vnoise, Dither, Meadow, Motion, Object, Pattern, Rng, Scene, Wind};

pub const WORLD: f32 = 1500.0;
/// Px from the world's edge where the walls stand; a belt of trees hides them.
const BORDER: f32 = 96.0;
/// The shrine's yard, where the path from the south ends.
const YARD: [f32; 2] = [750.0, 420.0];
pub const START: [f32; 2] = [750.0, 1180.0];

/// Where the eight lanterns stand, and their stone: 0 granite, 1 mossy.
pub const LANTERNS: [([f32; 2], usize); 8] = [
    ([700.0, 1075.0], 0),
    ([1010.0, 1150.0], 1),
    ([1225.0, 900.0], 0),
    ([1040.0, 650.0], 1),
    ([806.0, 408.0], 0),
    ([430.0, 330.0], 1),
    ([320.0, 690.0], 0),
    ([420.0, 1060.0], 1),
];

pub fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// The scene, what is solid in it, and the index in `Scene::objects` of each lantern.
pub fn build(assets: &Assets, seed: u64) -> Result<(Scene, World, Vec<usize>), String> {
    let find = |id: &str| assets.def(id).ok_or_else(|| format!("no object called {id} in the assets: see the export command in main.rs"));
    let (grass, pampas, maple, pine, rock) = (find("grass")?, find("pampas")?, find("maple")?, find("pine")?, find("rock")?);
    let (shrine, fence, out) = (find("shrine")?, find("fence")?, find("lantern-out")?);
    let mut rng = Rng(seed.max(1));
    let meadow = Meadow { yard: YARD, yard_r: 95.0, swing: 70.0, swing_len: 800.0, half: 12.0, stream: None };
    let thing = |def: usize, paint: usize, pos: [f32; 2], turn: f32, size: f32| Object {
        def: assets.sized(def, size),
        paint: paint % assets.defs[def].paints.len(),
        pos,
        turn,
        alt: 0.0,
        phase: 0.0,
        motion: Motion::Still,
        sway: None,
        flash: 0.0,
        solid: None,
        scale: 1.0,
        ..Object::default()
    };
    let near_lantern = |at: [f32; 2], r: f32| LANTERNS.iter().any(|l| dist(l.0, at) < r);
    let mut objects: Vec<Object> = LANTERNS.iter().map(|&(at, paint)| thing(out, paint, at, 0.0, 1.5)).collect();
    let lanterns = (0..LANTERNS.len()).collect();
    objects.push(thing(shrine, 1, [YARD[0], YARD[1] - 60.0], 0.0, 2.0));

    let plant = |objects: &mut Vec<Object>, rng: &mut Rng, at: [f32; 2], green: bool| {
        let sway = Some(0.07 + rng.f() * 0.04);
        let (pick, turn, size) = (rng.f(), rng.f() * TAU, 1.7 + rng.f() * 0.6);
        let (def, paint) = if pick < 0.7 { (pine, (pick * 10.0) as usize % 2) } else { (maple, if green { 2 } else { (pick * 100.0) as usize % 3 }) };
        objects.push(Object { sway, ..thing(def, paint, at, turn, size) });
    };
    // the wood round the meadow: two ragged rows inside the world's edge
    for side in 0..4 {
        for row in 0..2 {
            for k in 0..((WORLD - 40.0) / 36.0) as usize {
                let along = 20.0 + (k as f32 + row as f32 * 0.5 + rng.f() * 0.5) * 36.0;
                let deep = 22.0 + row as f32 * 38.0 + rng.f() * 22.0;
                let at = [[along, deep], [along, WORLD - deep], [deep, along], [WORLD - deep, along]][side];
                plant(&mut objects, &mut rng, at, true);
            }
        }
    }
    // a tree up to 190 px south of a lantern would stand in front of it in the picture
    let hides = |at: [f32; 2]| LANTERNS.iter().any(|l| (at[0] - l.0[0]).abs() < 55.0 && at[1] > l.0[1] && at[1] < l.0[1] + 190.0);
    // single trees in the open, clear of the path, the lanterns and the start
    let mut trees: Vec<[f32; 2]> = Vec::new();
    for _ in 0..2000 {
        let at = [150.0 + rng.f() * (WORLD - 300.0), 150.0 + rng.f() * (WORLD - 300.0)];
        if trees.len() < 26 && meadow.off_path(at) > 45.0 && !near_lantern(at, 95.0) && !hides(at) && dist(at, START) > 110.0 && !trees.iter().any(|&t| dist(t, at) < 90.0) {
            trees.push(at);
            plant(&mut objects, &mut rng, at, false);
        }
    }
    let mut rocks = 0;
    while rocks < 30 {
        let at = [110.0 + rng.f() * (WORLD - 220.0), 110.0 + rng.f() * (WORLD - 220.0)];
        if meadow.off_path(at) < 18.0 || near_lantern(at, 50.0) || dist(at, START) < 60.0 || trees.iter().any(|&t| dist(t, at) < 30.0) {
            continue;
        }
        rocks += 1;
        objects.push(thing(rock, rng.below(3), at, rng.f() * TAU, 0.9 + rng.f() * 1.1));
    }
    // a fence where the path leaves southward
    let south = WORLD - BORDER;
    for k in -1..=1 {
        objects.push(thing(fence, 0, [meadow.path_x(south) + k as f32 * 48.0, south + 8.0], 0.0, 1.5));
    }
    for _ in 0..34 {
        let at = [120.0 + rng.f() * (WORLD - 240.0), 120.0 + rng.f() * (WORLD - 240.0)];
        let paint = rng.below(3);
        for _ in 0..4 + rng.below(6) {
            let (a, r) = (rng.f() * TAU, rng.f().sqrt() * 17.0);
            let p = [at[0] + a.cos() * r, at[1] + a.sin() * r];
            if meadow.off_path(p) > 10.0 && !near_lantern(p, 34.0) {
                objects.push(Object { sway: Some(0.6), ..thing(pampas, paint, p, rng.f() * TAU, 1.2 + rng.f() * 0.5) });
            }
        }
    }
    // grass in drifts, none on the path or where the shader paints bare earth (`Meadow::bare` over 0.63)
    let n = (WORLD / 8.0) as usize;
    for j in 0..n {
        for i in 0..n {
            let at = [(i as f32 + 0.1 + rng.f() * 0.8) * 8.0, (j as f32 + 0.1 + rng.f() * 0.8) * 8.0];
            let (luck, size, turn) = (rng.f(), rng.f(), rng.f() * TAU);
            let drift = vnoise([at[0] + 777.0, at[1] + 131.0], 130.0) * 0.7 + vnoise([at[0] + 39.0, at[1] + 555.0], 37.0) * 0.3;
            let thick = 0.05 + 0.8 * ((drift - 0.38) / 0.22).clamp(0.0, 1.0);
            if meadow.off_path(at) < 5.0 + luck * 6.0 || Meadow::bare(at) > 0.61 || luck > thick || near_lantern(at, 13.0) {
                continue;
            }
            let tone = vnoise([at[0] + 1234.0, at[1] + 4321.0], 230.0) + (size - 0.5) * 0.2;
            let paint = if tone > 0.63 { 1 } else if tone < 0.3 { 2 } else { 0 };
            objects.push(thing(grass, paint, at, turn, 0.9 + size * 0.5 + drift * 0.3));
        }
    }

    let mut scene = Scene::new(objects, [WORLD, WORLD], None, Effects::new(&assets.sprites));
    scene.wind = Wind { dir: [1.0, 0.3], strength: 0.4, gust_len: 340.0, gust_speed: 90.0 };
    scene.meadow = Some(meadow);
    // the lanterns fade into the dark in a checkered pattern
    scene.dither = Dither { pattern: Pattern::Fine, steps: 4.0 };
    scene.focus = START;

    let mut solid = World::from_scene(assets, &scene, 1.0).colliders;
    let wall = |pos: [f32; 2], half: [f32; 2]| Collider { pos, shape: Shape::Box { half, rot: [1.0, 0.0] }, z: [0.0, 1000.0], tag: usize::MAX };
    let h = WORLD * 0.5;
    solid.push(wall([h, BORDER - 100.0], [h + 200.0, 100.0]));
    solid.push(wall([h, WORLD - BORDER + 100.0], [h + 200.0, 100.0]));
    solid.push(wall([BORDER - 100.0, h], [100.0, h]));
    solid.push(wall([WORLD - BORDER + 100.0, h], [100.0, h]));
    Ok((scene, World::new(solid), lanterns))
}
