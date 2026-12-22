//! The fight test's arena: a small yard to check the fight in, piece by piece.

use susuki::assets::Assets;
use susuki::effects::Effects;
use susuki::scene::{vnoise, Meadow, Motion, Object, Rng, Scene};
use std::f32::consts::PI;

/// Where the fight test's cast stands.
pub struct Arena {
pub player: [f32; 2],
pub dummy: [f32; 2],
/// Index of the solid object the script runs the player into.
pub wall: usize,
}

/// A small arena on the meadow's painted ground for the fight test: something solid to run into north of the player (a shrine
/// if there is one, otherwise an apartment), open ground east of it for the fight, and round that whatever
/// field objects exist: a fence, rocks, trees, a lantern, banners, and grass and pampas to wade through.
/// With none of those (the city's objects only) it gets parked cars and apartments instead. Objects whose art
/// names no solid part but plainly are solid get their footprint as one.
pub fn build(assets: &Assets, seed: u64) -> Result<(Scene, Arena), String> {
    let world = [720.0f32, 560.0];
    let c = [world[0] * 0.5, world[1] * 0.5];
    let mut rng = Rng(seed.max(1));
    let mut objects: Vec<Object> = Vec::new();
    let put = |objects: &mut Vec<Object>, rng: &mut Rng, id: &str, at: [f32; 2], turn: f32, solid: bool| -> bool {
        let Some(def) = assets.def(id) else { return false };
        let d = &assets.defs[def];
        objects.push(Object {
            def,
            paint: rng.below(d.paints.len()),
            pos: [c[0] + at[0], c[1] + at[1]],
            turn,
            alt: 0.0,
            phase: rng.f() * 4.0,
            motion: Motion::Still,
            sway: None,
            flash: 0.0,
            solid: if solid && d.solid.is_none() { Some(d.footprint()) } else { None },
            scale: 1.0,
            ..Object::default()
        });
        true
    };
    if !(put(&mut objects, &mut rng, "shrine", [0.0, -70.0], 0.0, true) || put(&mut objects, &mut rng, "apartment", [0.0, -70.0], 0.0, true)) {
        return Err("the fight test needs an object called shrine or apartment".to_string());
    }
    for k in -2..=2 {
        put(&mut objects, &mut rng, "fence", [k as f32 * 32.0, 100.0], 0.0, false);
    }
    for at in [[-70.0, -30.0], [-112.0, 52.0], [236.0, 96.0]] {
        let turn = rng.f() * 2.0 * PI;
        put(&mut objects, &mut rng, "rock", at, turn, false);
    }
    put(&mut objects, &mut rng, "maple", [-150.0, -92.0], 0.0, false);
    put(&mut objects, &mut rng, "maple", [250.0, -40.0], 1.0, false);
    put(&mut objects, &mut rng, "pine", [190.0, -116.0], 0.0, false);
    put(&mut objects, &mut rng, "pine", [-176.0, 112.0], 2.0, false);
    put(&mut objects, &mut rng, "lantern", [-44.0, -62.0], 0.0, false);
    put(&mut objects, &mut rng, "banner", [-64.0, -104.0], 0.0, false);
    put(&mut objects, &mut rng, "banner", [64.0, -104.0], 0.0, false);
    put(&mut objects, &mut rng, "torii", [0.0, 150.0], 0.0, false);
    if assets.def("grass").is_none() && assets.def("rock").is_none() {
        for at in [[-90.0, -20.0], [-96.0, 64.0], [226.0, 80.0]] {
            put(&mut objects, &mut rng, "car", at, 0.0, true);
        }
        for at in [[-150.0, -92.0], [190.0, -116.0]] {
            put(&mut objects, &mut rng, "apartment", at, 0.0, true);
        }
    }
    // grass over the fighting ground (the run at the wall stays bare, to be seen clearly), pampas at its ends
    for j in 0..20 {
        for i in 0..45 {
            let at = [-212.0 + (i as f32 + rng.f() * 0.8) * 10.0, -30.0 + (j as f32 + rng.f() * 0.8) * 9.0];
            let (turn, size) = (rng.f() * 2.0 * PI, rng.f());
            if put(&mut objects, &mut rng, "grass", at, turn, false) {
                // as the field plants it: one colour to a patch, not one to a tuft, and no two tufts one size
                let o = objects.last_mut().unwrap();
                let tone = vnoise([at[0] + 500.0, at[1] + 500.0], 90.0) + (size - 0.5) * 0.2;
                o.paint = (if tone > 0.6 { 1 } else if tone < 0.4 { 2 } else { 0 }) % assets.defs[o.def].paints.len();
                o.def = assets.sized(o.def, 1.1 + size * 0.5);
            }
        }
    }
    for at in [[-204.0, -58.0], [-196.0, -50.0], [-214.0, -46.0], [214.0, 30.0], [222.0, 40.0], [208.0, 44.0], [-190.0, 150.0], [150.0, 162.0], [160.0, 170.0]] {
        put(&mut objects, &mut rng, "pampas", at, 0.0, false);
    }
    let arena = Arena { player: c, dummy: [c[0] + 90.0, c[1] + 30.0], wall: 0 };
    let mut scene = Scene::new(objects, world, None, Effects::new(&assets.sprites));
    scene.focus = arena.player;
    // the field's painted ground and dusk, with the yard and the path far out of sight: grass is looked at
    // against the ground it will stand on in the field, not against black
    scene.meadow = Some(Meadow { yard: [-9000.0, -9000.0], yard_r: 1.0, swing: 0.0, swing_len: 1.0, half: 1.0, stream: None });
    scene.update(0.0);
    Ok((scene, arena))
}
