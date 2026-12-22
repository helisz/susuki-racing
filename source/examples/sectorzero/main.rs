//! Sector Zero (Bio-Purge): a twin-stick fight in a dark underground lab.
//!
//!   cargo run --release --example sectorzero                              play it in a window
//!   cargo run --release --example sectorzero -- --bench                   the stand-in marine clears the lab, off-screen
//!   cargo run --release --example sectorzero -- --bench --scene lab --frames 600 --shot out/sectorzero.png --shot-scale 2
//!
//! `lab.rs` builds Lab 07's floor and walls, `game.rs` is the fight (weapons, aliens, waves, loot, decals and the
//! stand-in marine), `hud.rs` is the HUD and menus, `sounds.rs` makes every sound from noise and tones. The assets in
//! `examples/sectorzero/assets` are drawn in code by `node examples/sectorzero/tools/make-art.js`.

mod game;
mod hud;
mod lab;
mod settings;
mod sounds;

use game::{Auto, Game, Input, DASH_CD, PLAYER_MAX_ARMOR, PLAYER_MAX_HP, WAVES};
use hud::{Hud, Screen, Standing};
use settings::Settings;
use susuki::app::{self, Args, Ask, Keys, Play, Setup};
use susuki::assets::Assets;
use susuki::scene::Scene;
use susuki::sound::Sound;
use susuki::ui::{Ui, UiInput};

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const HELP: &str = "\
sectorzero [options]

  (no mode)       open a window on Lab 07: WASD or arrows move, the mouse aims the flashlight, hold the left mouse
                  button (or tap J) to fire, Space or Shift dashes through danger, Q and E switch guns, F (or the
                  right mouse button) turns the flashlight on and off, Esc pauses
  --bench         draw the fight off-screen while a stand-in marine plays all three waves; prints PASS/FAIL lines and
                  the exit code is 1 if a check fails
  --scene NAME    lab (the only scene)
  --ui NAME       show a screen from the start, for pictures: title, playing, pause, options, controls, won, lost
";

/// The game as the window and benchmark run it.
struct Sector {
    game: Game,
    pilot: Auto,
    hud: Hud,
    sounds: sounds::Sounds,
    /// A short hold on fire for a tap of J (the mouse's held button is read through `mouse_held`).
    fire_hold: f32,
    mouse_held: bool,
}

impl Sector {
    fn new(game: Game, pilot: Auto, screen: Screen, settings: Settings) -> Sector {
        Sector { game, pilot, hud: Hud::new(screen, settings), sounds: sounds::Sounds::new(), fire_hold: 0.0, mouse_held: false }
    }

    fn standing(&self, ui: &Ui, input: &UiInput) -> Standing {
        let g = &self.game;
        let foes_at: Vec<[f32; 2]> = g.enemies.iter().filter(|e| e.alive).map(|e| e.pos).collect();
        let bars: Vec<([f32; 2], f32, bool)> = g
            .enemies
            .iter()
            .filter(|e| e.alive && (e.kind.spec().big || e.hurt_show > 0.0))
            .map(|e| (e.pos, (e.hp / e.max_hp).clamp(0.0, 1.0), e.kind.spec().big))
            .collect();
        let over = if g.lost {
            Some((false, g.over_t))
        } else if g.won {
            Some((true, g.over_t))
        } else {
            None
        };
        let _ = ui;
        Standing {
            hp: g.player.hp / PLAYER_MAX_HP,
            armor: g.player.armor / PLAYER_MAX_ARMOR,
            hp_num: g.player.hp,
            armor_num: g.player.armor,
            coins: g.player.coins,
            kills: g.player.kills,
            wave: g.wave,
            waves: WAVES,
            foes: foes_at.len(),
            weapon: g.player.weapon,
            ammo: g.player.ammo,
            dash_ready: 1.0 - (g.player.dash_cd / DASH_CD).clamp(0.0, 1.0),
            flashlight: g.flashlight_on,
            hurt: g.hurt_flash,
            message: g.message.clone(),
            over,
            foes_at,
            bars,
            reticle: if self.hud.screen == Screen::Playing { input.pointer } else { None },
            recoil: g.recoil,
        }
    }
}

/// Screen px (picture px, since the HUD is drawn at the picture's resolution) to a place on the floor.
fn picture_to_world(ui: &Ui, p: [f32; 2]) -> [f32; 2] {
    let (dx, dy) = (p[0] - ui.size[0] * 0.5, p[1] - ui.size[1] * 0.5);
    let sq = ui.view.squash.max(1e-3);
    let (s, c) = ui.view.angle.sin_cos();
    let rx = dx * c + (dy / sq) * s;
    let ry = -dx * s + (dy / sq) * c;
    [ui.view.center[0] + rx, ui.view.center[1] + ry]
}

impl Play for Sector {
    fn update(&mut self, scene: &mut Scene, assets: &Assets, keys: &Keys, cam_angle: f32, dt: f32) {
        if self.hud.base() == Screen::Title || self.hud.screen != Screen::Playing {
            return;
        }
        let mv = susuki::scene::screen_to_world(keys.mv, cam_angle);
        self.fire_hold = (self.fire_hold - dt).max(0.0);
        if keys.primary {
            self.fire_hold = 0.10;
        }
        let input = Input {
            mv,
            aim: self.game.aim,
            fire: self.mouse_held || self.fire_hold > 0.0,
            dash: keys.secondary,
            switch: if keys.skills[0] { -1 } else if keys.skills[1] { 1 } else { 0 },
            flashlight: keys.skills[2],
        };
        self.game.update(scene, assets, &input, dt);
        if !self.hud.settings.shake {
            (scene.shake.amount, scene.shake.offset) = (0.0, [0.0, 0.0]);
        }
    }

    fn ui(&mut self, ui: &mut Ui, input: &UiInput) -> Ask {
        let was = self.hud.screen;
        if self.hud.screen == Screen::Playing {
            if let Some(p) = input.pointer {
                let world = picture_to_world(ui, p);
                self.game.aim_at(world);
            }
        }
        self.mouse_held = input.held && self.hud.screen == Screen::Playing;
        let now = self.standing(ui, input);
        let ask = self.hud.draw(ui, input, &now);
        if self.hud.screen != was {
            self.mouse_held = false;
            self.fire_hold = 0.0;
        }
        ask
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

    fn auto(&mut self, scene: &mut Scene, assets: &Assets, _cam_angle: f32, dt: f32) {
        let input = self.pilot.frame(&self.game, dt);
        self.game.update(scene, assets, &input, dt);
        if !self.hud.settings.shake {
            (scene.shake.amount, scene.shake.offset) = (0.0, [0.0, 0.0]);
        }
    }

    fn done(&self) -> bool {
        self.pilot.done(&self.game)
    }

    fn report(&self, cut: bool) -> bool {
        self.pilot.report(&self.game, cut)
    }

    fn focus(&self) -> [f32; 2] {
        self.game.focus()
    }

    fn status(&self) -> String {
        let g = &self.game;
        let foes = g.enemies.iter().filter(|e| e.alive).count();
        format!("health {:.0}, armour {:.0}, wave {}/{}, {foes} hostiles, {} coins", g.player.hp, g.player.armor, g.wave + 1, WAVES, g.player.coins)
    }

    fn stats(&self) -> String {
        self.game.stats_line()
    }
}

/// The screen the game opens on: the one `--ui` names; otherwise the title the first time a person plays, and
/// straight into the fight after that and whenever a script or benchmark plays.
fn first_screen(args: &Args) -> Screen {
    static PLAYED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let again = PLAYED.swap(true, std::sync::atomic::Ordering::Relaxed);
    match args.ui.as_deref() {
        Some("title") => Screen::Title,
        Some("playing") => Screen::Playing,
        Some("pause") => Screen::Paused,
        Some("options") => Screen::Options,
        Some("controls") => Screen::Controls,
        Some("won") => Screen::Won,
        Some("lost") => Screen::Lost,
        _ if again || args.bench || args.script => Screen::Playing,
        _ => Screen::Title,
    }
}

fn settings(args: &Args) -> Settings {
    if args.bench || args.script || args.hidden {
        Settings::default()
    } else {
        Settings::load()
    }
}

fn make(args: &Args, assets: &Assets) -> Result<Setup, String> {
    match args.scene.as_deref().unwrap_or("lab") {
        "lab" => {
            let mut scene = lab::build(assets)?;
            let game = Game::new(assets, &mut scene)?;
            let play: Box<dyn Play> = Box::new(Sector::new(game, Auto::new(), first_screen(args), settings(args)));
            Ok(Setup { play: Some(play), keep_in: true, scale: 2.0, tilt: 30.0, ..Setup::new(scene) })
        }
        other => Err(format!("unknown scene {other}: there is lab")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let help = format!("{HELP}{}", app::OPTIONS);
    app::main_with(&["assets", "examples/sectorzero/assets"], "Sector Zero", &help, &|_| true, &make);
}

/// In a browser: the assets and the level come in one pack, which tools/build-web.js writes before it builds this.
#[cfg(target_arch = "wasm32")]
fn main() {
    app::web_with(&["assets", "examples/sectorzero/assets"], "Sector Zero", include_bytes!("../../target/sectorzero.pack"), &make);
}
