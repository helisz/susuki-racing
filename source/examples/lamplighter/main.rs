//! Lamplighter: a quiet game. It is getting dark over the meadow; light eight stone lanterns before night has fallen.
//!
//!   cargo run --release --example lamplighter                          play it
//!   cargo run --release --example lamplighter -- --bench               a stand-in player lights them all, off-screen
//!   cargo run --release --example lamplighter -- --bench --scene late  it lights one and night falls: the lost screen
//!   cargo test --release --example lamplighter                         the menus, pausing and starting again
//!
//! `meadow.rs` plants the meadow, `game.rs` has the rules, `hud.rs` the screens, `pilot.rs` the stand-in player.
//! The meadow's objects are the shared ones in assets/. The unlit lantern and the lamplighter are the game's own:
//! they are drawn in art/ and exported into this folder's assets/, which is loaded after the shared pack (`PACKS`).
//! To make assets/ again, from the repository's root:
//!   node tools/export.js --out examples/lamplighter/assets --over assets \
//!     examples/lamplighter/art/lantern-out.html examples/lamplighter/art/lamplighter.html
//! There is no browser build of it yet: that needs a pack with these assets (`--pack`) and a `main` with `app::web_with`.

mod game;
mod hud;
mod meadow;
mod pilot;
mod sounds;

use game::{Game, LIMIT};
use hud::{Hud, Screen};
use pilot::Pilot;
use susuki::app::{self, Args, Ask, Keys, Play, Setup};
use susuki::assets::Assets;
use susuki::scene::Scene;
use susuki::sound::Sound;
use susuki::ui::{Ui, UiInput};

/// The packs the game loads, as one set of assets: the shared objects, then the few of its own.
const PACKS: [&str; 2] = ["assets", "examples/lamplighter/assets"];
const HELP: &str = "\
lamplighter [options]

  (no mode)         open a window: WASD or arrows walk, E (or the left mouse button, F, Space) lights the lantern
                    you stand at, Esc pauses, M turns the sound off and on
  --scene NAME      meadow (default): the game. With --bench a stand-in player lights all eight lanterns.
                    late: the same with 12 seconds left. With --bench one lantern is lit and night falls
  --ui NAME         here: title, pause, won or lost
";

struct Lamplighter {
    game: Game,
    hud: Hud,
    pilot: Pilot,
    sounds: sounds::Sounds,
}

impl Play for Lamplighter {
    fn update(&mut self, scene: &mut Scene, _assets: &Assets, keys: &Keys, cam_angle: f32, dt: f32) {
        // on the title the grass moves and the dusk waits
        if self.hud.screen != Screen::Title {
            self.game.update(scene, keys, cam_angle, dt);
        }
    }

    fn auto(&mut self, scene: &mut Scene, _assets: &Assets, cam_angle: f32, dt: f32) {
        self.pilot.step(&mut self.game, scene, cam_angle, dt);
    }

    fn done(&self) -> bool {
        self.pilot.done(&self.game)
    }

    fn report(&self, cut: bool) -> bool {
        self.pilot.report(&self.game, &self.hud, cut)
    }

    fn focus(&self) -> [f32; 2] {
        // behind an end screen's menu the camera glides off, so that the last lantern is seen below or above it
        let [x, y] = self.game.pos;
        match self.hud.screen {
            Screen::Won | Screen::Lost => [x, if y > meadow::WORLD * 0.5 { y - 230.0 } else { y + 190.0 }],
            _ => [x, y],
        }
    }

    fn ui(&mut self, ui: &mut Ui, input: &UiInput) -> Ask {
        self.hud.draw(ui, input, &self.game)
    }

    fn has_menu(&self) -> bool {
        true
    }

    /// This leaves E to the game.
    fn fixed_camera(&self) -> bool {
        true
    }

    fn paused(&self) -> bool {
        self.hud.screen == Screen::Paused
    }

    fn has_sound(&self) -> bool {
        true
    }

    fn sound(&mut self, scene: &Scene, sound: &mut Sound, _cam_angle: f32) {
        self.sounds.frame(&self.game, scene, sound);
    }

    fn status(&self) -> String {
        format!("{} of {} lit, {:.0} s left", self.game.lit(), self.game.lanterns.len(), self.game.left())
    }

    fn stats(&self) -> String {
        format!("{} of {} lanterns lit, {} solid shapes", self.game.lit(), self.game.lanterns.len(), self.game.world.colliders.len())
    }
}

/// The title the first time a person plays; straight into the meadow after that, and for the stand-in player.
fn first_screen(args: &Args) -> Screen {
    static PLAYED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let again = PLAYED.swap(true, std::sync::atomic::Ordering::Relaxed);
    match args.ui.as_deref() {
        _ if again => Screen::Playing,
        Some("title") => Screen::Title,
        Some("pause") => Screen::Paused,
        Some("won") => Screen::Won,
        Some("lost") => Screen::Lost,
        _ if args.bench || args.script => Screen::Playing,
        _ => Screen::Title,
    }
}

fn play(args: &Args, assets: &Assets) -> Result<(Lamplighter, Scene), String> {
    let (clock, wanted) = match args.scene.as_deref().unwrap_or("meadow") {
        "meadow" => (0.0, meadow::LANTERNS.len()),
        "late" => (LIMIT - 12.0, 1),
        other => return Err(format!("unknown scene {other}: there are meadow and late")),
    };
    let (game, scene) = Game::new(assets, clock, args.day)?;
    let sounds = sounds::Sounds::new(&game);
    Ok((Lamplighter { game, hud: Hud::new(first_screen(args)), pilot: Pilot::new(wanted), sounds }, scene))
}

fn make(args: &Args, assets: &Assets) -> Result<Setup, String> {
    let (play, scene) = play(args, assets)?;
    Ok(Setup { play: Some(Box::new(play)), keep_in: true, scale: 3.0, tilt: 30.0, ..Setup::new(scene) })
}

fn main() {
    app::main_with(&PACKS, "Lamplighter", &format!("{HELP}{}", app::OPTIONS), &|_| false, &make);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const DT: f32 = 1.0 / 60.0;

    fn start(list: &str) -> (Lamplighter, Scene, Assets) {
        let args = app::parse(list.split_whitespace().map(str::to_string), "").unwrap();
        let assets = susuki::assets::load_packs(&PACKS.map(Path::new), None).unwrap();
        let (play, scene) = play(&args, &assets).unwrap();
        (play, scene, assets)
    }

    /// A frame as the window runs it.
    fn frame(p: &mut Lamplighter, scene: &mut Scene, assets: &Assets, input: UiInput) -> Ask {
        if !p.paused() {
            p.update(scene, assets, &Keys::default(), 0.0, DT);
        }
        let mut ui = Ui::default();
        ui.clear([533.0, 300.0]);
        p.ui(&mut ui, &UiInput { dt: DT, ..input })
    }

    /// Night falls, the lost screen comes, Enter asks for a new game, and that one starts at dusk although the
    /// engine hands it the old scene's time of day.
    #[test]
    fn lost_then_again() {
        let (mut p, mut scene, assets) = start("--bench --scene late");
        for _ in 0..60 * 15 {
            assert!(frame(&mut p, &mut scene, &assets, UiInput::default()) == Ask::Nothing);
        }
        assert_eq!(p.hud.screen, Screen::Lost);
        assert!(frame(&mut p, &mut scene, &assets, UiInput { accept: true, ..UiInput::default() }) == Ask::Restart);

        let (mut q, mut fresh, assets) = start("--bench");
        fresh.day = scene.day;
        assert_eq!(fresh.day, Some(game::NIGHT));
        frame(&mut q, &mut fresh, &assets, UiInput::default());
        assert!((fresh.day.unwrap() - game::DUSK).abs() < 0.001, "the new game begins at {:?}", fresh.day);
        assert_eq!((q.game.lit(), q.game.end), (0, None));
    }

    /// Escape pauses and the clock stands still; Escape again goes on.
    #[test]
    fn pause_stops_the_clock() {
        let (mut p, mut scene, assets) = start("--bench");
        let back = UiInput { back: true, ..UiInput::default() };
        frame(&mut p, &mut scene, &assets, back);
        let at = p.game.clock;
        for _ in 0..30 {
            frame(&mut p, &mut scene, &assets, UiInput::default());
        }
        assert!(p.paused() && p.game.clock == at);
        frame(&mut p, &mut scene, &assets, back);
        frame(&mut p, &mut scene, &assets, UiInput::default());
        assert!(!p.paused() && p.game.clock > at);
    }
}
