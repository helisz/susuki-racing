//! A small game built on the engine: a swordsman in a windy meadow at dusk, a path through a torii to a shrine,
//! and bandits waiting there.
//!
//!   cargo run --release --example field                               play it
//!   cargo run --release --example field -- --bench                    a stand-in player walks it and fights, off-screen
//!   cargo run --release --example field -- --bench --scene fight-test a scripted fight with PASS/FAIL checks
//!
//! `field.rs` plants the meadow, `arena.rs` builds the fight test's yard, `game.rs` is the fight itself. The
//! engine gives the drawing, the wind, the sprites, the particles and the collisions.

mod arena;
mod field;
mod game;
mod hud;
mod settings;
mod sounds;

use game::reel::Reel;
use game::{Auto, Game, Input, Script, State, What};
use hud::{Hud, Screen, Standing};
use settings::Settings;
use susuki::app::{self, Args, Ask, Keys, Play, Setup};
use susuki::ui::{Ui, UiInput};
use susuki::assets::Assets;
use susuki::level::Level;
use susuki::scene::Scene;
use susuki::sound::Sound;

/// The level the field plays unless told otherwise.
const LEVEL: &str = "levels/field.json";

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const HELP: &str = "\
field [options]

  (no mode)         open a window with the field: WASD or arrows run, the left mouse button (or J) strikes, the
                    right one (or F) guards: just before a cut lands it turns it aside. Q whirls and E looses a gale
                    (both cost spirit), R or Space dashes, Esc pauses
  --scene NAME      field (default): a windy meadow at dusk with a path through a torii to a shrine and bandits
                    waiting there. With --bench a stand-in player walks it and fights.
                    fight-test: a small arena with a swordsman to play and a bandit to fight. With --bench a
                    script plays it (run at a wall, dash, slash out of and in range, kill, be hit) and prints
                    PASS or FAIL lines; the exit code is 1 if any check fails
                    reel-NAME: a shot of the trailer, see tools/make-reel.js
                    tiles: no game, a picture of the ground tile layer: stone paths, a checkered floor and painted
                    markings laid over a meadow, from levels/tiles.json (made by tools/make-tiles.js)
  --level FILE      field: play this level file (default levels/field.json; if that is missing the field is planted by rule)
  --save-level FILE field: plant the field by rule and write it as a level file
";

/// Who plays when nobody is at the keys: the fight test's script, which checks what happens, or the field's
/// stand-in player, which only plays.
enum Pilot {
    Test(Script),
    Auto(Auto),
    Reel(Reel),
}

/// The game as the engine's window and benchmark run it.
struct Fight {
    game: Game,
    pilot: Pilot,
    hud: Hud,
    sounds: sounds::Sounds,
    /// Bandits when the fight began, and seconds since the last of them fell.
    foes_at_start: usize,
    quiet: f32,
    /// `Game::ticks` up to which the HUD has seen what happened.
    seen: u64,
}

impl Fight {
    fn new(game: Game, pilot: Pilot, screen: Screen, settings: Settings) -> Fight {
        let foes_at_start = game.actors.iter().filter(|a| a.team != 0).count();
        Fight { game, pilot, hud: Hud::new(screen, settings), sounds: sounds::Sounds::new(), foes_at_start, quiet: 0.0, seen: 0 }
    }

    fn foes(&self) -> usize {
        self.game.actors.iter().filter(|a| a.alive() && a.team != 0).count()
    }
}

/// The screen the field opens on: the one `--ui` names; otherwise the title the first time a person plays, and
/// straight into the fight after that and whenever a script plays.
fn first_screen(args: &Args) -> Screen {
    static PLAYED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let again = PLAYED.swap(true, std::sync::atomic::Ordering::Relaxed);
    match args.ui.as_deref() {
        Some("title") => Screen::Title,
        Some("pause") => Screen::Paused,
        Some("options") => Screen::Options,
        Some("controls") => Screen::Controls,
        Some("won") => Screen::Won,
        Some("lost") => Screen::Lost,
        _ if again || args.bench || args.script => Screen::Playing,
        _ => Screen::Title,
    }
}

/// A person's own settings; a script or a benchmark always has the same ones, and writes none.
fn settings(args: &Args) -> Settings {
    if args.bench || args.script || args.hidden { Settings::default() } else { Settings::load() }
}

impl Play for Fight {
    fn update(&mut self, scene: &mut Scene, _assets: &Assets, keys: &Keys, cam_angle: f32, dt: f32) {
        // on the title the field is alive but nobody moves; once the fight is over the keys do nothing
        if self.hud.base() == Screen::Title {
            return;
        }
        let input = if self.hud.screen == Screen::Playing { Input { mv: keys.mv, slash: keys.primary, dash: keys.secondary, skills: keys.skills } } else { Input::default() };
        self.game.update(scene, &input, cam_angle, dt);
        if !self.hud.settings.shake {
            (scene.shake.amount, scene.shake.offset) = (0.0, [0.0, 0.0]);
        }
        self.quiet = if self.foes() == 0 { self.quiet + dt } else { 0.0 };
    }

    fn ui(&mut self, ui: &mut Ui, input: &UiInput) -> Ask {
        // the trailer is filmed without the UI
        if matches!(self.pilot, Pilot::Reel(_)) {
            return Ask::Nothing;
        }
        let player = self.game.actors.get(self.game.player);
        let over_for = match player {
            Some(p) if !p.alive() => Some((false, p.state_time)),
            _ if self.foes_at_start > 0 && self.foes() == 0 => Some((true, self.quiet)),
            _ => None,
        };
        let me = self.game.player;
        let (near, crowd) = self.game.company();
        let mut now = Standing {
            health: player.map_or(0.0, |p| (p.health / p.kind.health).clamp(0.0, 1.0)),
            foes: self.foes(),
            foes_at_start: self.foes_at_start,
            spirit: self.game.spirit,
            ready: self.game.ready(),
            running: player.is_some_and(|p| p.state == State::Run),
            threat: self.game.threat().map(|a| a.pos),
            near,
            crowd,
            hurt: self.game.actors.iter().filter(|a| a.team != 0 && a.alive() && a.health < a.kind.health).map(|a| (a.pos, a.health / a.kind.health)).collect(),
            over_for,
            ..Standing::default()
        };
        // a whirl's cuts are told as swings and hits too, but they are not the strike
        let striking = player.is_some_and(|p| p.state == State::Slash);
        for e in self.game.events.iter().filter(|e| e.tick > self.seen) {
            match e.what {
                What::Swing { by } if by == me && striking => now.used[0] = true,
                What::Dash { by } if by == me => now.used[1] = true,
                What::Guard { by } if by == me => now.used[2] = true,
                What::Whirl { by } if by == me => now.used[3] = true,
                What::Gale { by } if by == me => now.used[4] = true,
                What::Parry { by, .. } if by == me => now.turned = true,
                What::Hit { by, .. } if by == me && striking => now.landed = true,
                What::Refused { by } if by == me => now.refused = true,
                _ => {}
            }
        }
        self.seen = self.game.ticks;
        self.hud.draw(ui, input, &now)
    }

    fn has_sound(&self) -> bool {
        true
    }

    fn sound(&mut self, scene: &Scene, sound: &mut Sound, cam_angle: f32) {
        self.sounds.frame(&self.game, scene, sound, cam_angle, &mut self.hud);
    }

    fn fixed_camera(&self) -> bool {
        true
    }

    fn has_menu(&self) -> bool {
        true
    }

    fn paused(&self) -> bool {
        self.hud.base() == Screen::Paused
    }

    fn auto(&mut self, scene: &mut Scene, assets: &Assets, cam_angle: f32, dt: f32) {
        match &mut self.pilot {
            Pilot::Test(script) => script.frame(&mut self.game, scene, assets, cam_angle, dt),
            Pilot::Auto(auto) => auto.frame(&mut self.game, scene, cam_angle, dt),
            Pilot::Reel(reel) => reel.frame(&mut self.game, scene, dt),
        }
    }

    fn done(&self) -> bool {
        match &self.pilot {
            Pilot::Test(script) => script.done(),
            Pilot::Auto(auto) => auto.done(),
            Pilot::Reel(reel) => reel.done(),
        }
    }

    fn report(&self, cut: bool) -> bool {
        match &self.pilot {
            Pilot::Test(script) => script.report(cut),
            Pilot::Auto(auto) => {
                auto.report(cut);
                true
            }
            Pilot::Reel(reel) => {
                reel.report();
                true
            }
        }
    }

    fn camera(&self) -> Option<([f32; 2], f32)> {
        if let Pilot::Reel(reel) = &self.pilot { Some(reel.camera()) } else { None }
    }

    fn pace(&self) -> f32 {
        if let Pilot::Reel(reel) = &self.pilot { reel.pace() } else { 1.0 }
    }

    fn focus(&self) -> [f32; 2] {
        self.game.focus()
    }

    /// The window's title says how the fight stands too.
    fn status(&self) -> String {
        let health = self.game.actors.get(self.game.player).map_or(0.0, |p| p.health);
        let foes = self.game.actors.iter().filter(|a| a.alive() && a.team != 0).count();
        format!("health {health:.0}, {foes} bandits left")
    }

    fn stats(&self) -> String {
        let g = &self.game;
        format!("{} actors, {} solid shapes, {} ticks stepped and {} skipped by hit-stop", g.actors.len(), g.world.colliders.len(), g.ticks, g.frozen)
    }
}

fn make(args: &Args, assets: &Assets) -> Result<Setup, String> {
    match args.scene.as_deref().unwrap_or("field") {
        "field" => {
            // The field is a level file. `--save-level FILE` plants it afresh by rule (field.rs) and writes it;
            // `--level FILE` plays another; with neither it plays levels/field.json, or plants one if that is gone.
            let file = args.level.clone().unwrap_or_else(|| std::path::PathBuf::from(LEVEL));
            let (mut scene, stage) = if let Some(out) = &args.save_level {
                let (scene, stage) = field::build(assets, 7)?;
                field::to_level(&scene, &stage, assets).save(out)?;
                println!("level written to {}", out.display());
                (scene, stage)
            } else if args.level.is_some() || susuki::files::is_file(&file) {
                field::from_level(&Level::load(&file)?, assets)?
            } else {
                field::build(assets, 7)?
            };
            let (game, auto) = Game::field(assets, &mut scene, stage)?;
            let play: Box<dyn Play> = Box::new(Fight::new(game, Pilot::Auto(auto), first_screen(args), settings(args)));
            Ok(Setup { play: Some(play), keep_in: true, scale: 3.0, tilt: 30.0, ..Setup::new(scene) })
        }
        shot if shot.starts_with("reel-") => {
            let (mut scene, stage) = field::from_level(&Level::load(std::path::Path::new(LEVEL))?, assets)?;
            let (mut game, _) = Game::field(assets, &mut scene, stage)?;
            let reel = Reel::new(&shot["reel-".len()..], &mut game, &mut scene)?;
            // the music is laid under the whole cut, not under each shot
            let mut quiet = Settings::default();
            quiet.music = 0.0;
            let play: Box<dyn Play> = Box::new(Fight::new(game, Pilot::Reel(reel), Screen::Playing, quiet));
            Ok(Setup { play: Some(play), keep_in: true, scale: 3.0, tilt: 30.0, ..Setup::new(scene) })
        }
        "fight-test" => {
            let (mut scene, arena) = arena::build(assets, 7)?;
            let (game, dummy) = Game::fight_test(assets, &mut scene, &arena)?;
            let play: Box<dyn Play> = Box::new(Fight::new(game, Pilot::Test(Script::new(&arena, dummy)), Screen::Playing, settings(args)));
            Ok(Setup { play: Some(play), ..Setup::new(scene) })
        }
        "tiles" => {
            let file = args.level.clone().unwrap_or_else(|| std::path::PathBuf::from("levels/tiles.json"));
            Ok(Setup::new(Level::load(&file)?.scene(assets)?))
        }
        other => Err(format!("unknown scene {other}: there are field, fight-test and tiles")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let help = format!("{HELP}{}", app::OPTIONS);
    app::main("field", &help, &|_| true, &make);
}

/// In a browser: the assets and the level come in one pack, which tools/build-web.js writes before it builds this.
#[cfg(target_arch = "wasm32")]
fn main() {
    app::web("field", include_bytes!("../../target/web-assets.pack"), &make);
}
