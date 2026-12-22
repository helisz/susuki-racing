//! The engine's own viewer: a city of sprite-stacked objects, and two scenes that test wind and flat sprites.
//!
//!   susuki                 a window with the city
//!   susuki --bench         no window: draws frames off-screen and prints timings
//!   susuki --compare       no window: draws each object like the skill's viewer and counts differing pixels
//!
//! The game built on the engine is an example: `cargo run --release --example field`.
//!
//! The `assets` folder this program loads is in the repository. The README says how to rebuild it.

use susuki::app::{self, Args, Setup};
use susuki::assets::Assets;
use susuki::effects::{Burst, Emitter};
use susuki::scene::Scene;

const HELP: &str = "\
susuki [options]

  (no mode)         open a window with the city
  --scene NAME      city (default), sway-test: a field of swaying cars with a walker pushing through them, or
                    sprite-test: the city with flat sprite characters, effects, flashes and a shake
  --count N         objects in the scene (default 10000 in the city, 4000 in the sway test, 2500 in the sprite test)
  --sway-object ID  sway-test: the object the field is made of (default car)
  --particles N     sprite-test: keep about N more spark particles in the air, to time many of them
";

fn make(args: &Args, assets: &Assets) -> Result<Setup, String> {
    match args.scene.as_deref().unwrap_or("city") {
        "city" => Ok(Setup { tour: true, ..Setup::new(Scene::city(assets, args.count.unwrap_or(10_000), 7)?) }),
        "sway-test" => Ok(Setup::new(Scene::sway_test(assets, &args.sway_object, args.count.unwrap_or(4000), 7)?)),
        "sprite-test" => {
            let mut scene = Scene::sprite_test(assets, args.count.unwrap_or(2500), 7)?;
            if let (Some(spark), true) = (assets.sprites.sheet("spark"), args.particles > 0) {
                // a fountain of sparks over the stage; a spark lives 0.425 s on average
                let shape = Burst { scatter: 90.0, ..scene.effects.preset(spark) };
                let pos = [scene.focus[0], scene.focus[1] + 100.0];
                scene.effects.emitters.push(Emitter { kind: spark, pos, height: 20.0, rate: args.particles as f32 / 0.425, left: f32::INFINITY, shape, owed: 0.0 });
            }
            Ok(Setup::new(scene))
        }
        other => Err(format!("unknown scene {other}: there are city, sway-test and sprite-test (the field is an example: cargo run --release --example field)")),
    }
}

fn main() {
    let help = format!("{HELP}{}", app::OPTIONS);
    app::main("susuki", &help, &|args| args.scene.as_deref() == Some("sprite-test"), &make);
}
