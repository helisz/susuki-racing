//! What the field sounds like. Every fight sound is made here from noise and a few tones when the game starts, so
//! there are no files to load; the wind and the rain are the engine's. Music is a file: music/field.ogg, .mp3, .flac
//! or .wav, if there is one.

use crate::game::{screen_to_world, Game, State, What};
use crate::hud::{Hud, Screen};
use crate::settings::Settings;
use susuki::files;
use susuki::scene::Scene;
use susuki::sound::{Clip, Filter, Noise, Sound, RATE};
use std::f32::consts::TAU;
use std::path::PathBuf;
use std::sync::OnceLock;

/// How loud the weather and the music are, while playing and in a menu.
const WEATHER: f32 = 0.75;
const MUSIC: f32 = 0.5;
const IN_MENU: f32 = 0.55;
/// Px from the middle of the picture at which a sound is all on one side, and at which it can no longer be heard.
const SIDE: f32 = 220.0;
const FAR: f32 = 420.0;
/// Px run between two footsteps.
const STRIDE: f32 = 24.0;

struct Bank {
    swing: Clip,
    swing_foe: Clip,
    hit: Clip,
    kill: Clip,
    hurt: Clip,
    clang: Clip,
    dash: Clip,
    whirl: Clip,
    gale: Clip,
    guard: Clip,
    parry: Clip,
    refused: Clip,
    step: Clip,
    /// A menu's choice moves, and something in it is taken.
    tick: Clip,
    take: Clip,
}

/// Makes a clip from a function of the time in seconds. The ends are eased so that nothing clicks.
fn make(secs: f32, mut f: impl FnMut(f32) -> f32) -> Clip {
    let n = (secs * RATE as f32) as usize;
    (0..n)
        .map(|i| {
            let edge = (i as f32 / 60.0).min((n - i) as f32 / 400.0).min(1.0);
            (f(i as f32 / RATE as f32) * edge).clamp(-1.0, 1.0)
        })
        .collect()
}

/// Rises from 0 to 1 at `at` and falls away at `fall` a second.
fn swell(t: f32, at: f32, fall: f32) -> f32 {
    if t < at { (t / at).powi(2) } else { (-(t - at) * fall).exp() }
}

/// Air cut by something moving: noise round a pitch that climbs to `high` at `at` and drops again.
fn air(secs: f32, at: f32, fall: f32, low: f32, high: f32, damp: f32, seed: u32) -> Clip {
    let (mut noise, mut f) = (Noise(seed), Filter::default());
    make(secs, |t| {
        let s = swell(t, at, fall);
        f.step(noise.next(), low + (high - low) * s, damp)[1] * s
    })
}

/// Struck steel: tones that do not fit each other, the high ones dying first.
fn steel(secs: f32, base: f32, fall: f32, bite: f32, seed: u32) -> Clip {
    let mut noise = Noise(seed);
    let parts = [(1.0, 0.5), (1.483, 0.42), (2.114, 0.34), (2.76, 0.3), (3.91, 0.22), (5.37, 0.14)];
    make(secs, |t| {
        let ring: f32 = parts.iter().map(|(k, a)| (t * base * k * TAU).sin() * a * (-t * fall * (0.5 + k * 0.5)).exp()).sum();
        ring * 0.45 + noise.next() * bite * (-t * 160.0).exp()
    })
}

/// A blade in a body: a thump that drops in pitch, and a short wet crack.
fn thump(secs: f32, from: f32, to: f32, fall: f32, crack: f32, seed: u32) -> Clip {
    let (mut noise, mut f, mut phase) = (Noise(seed), Filter::default(), 0.0f32);
    make(secs, |t| {
        phase += (to + (from - to) * (-t * 30.0).exp()) / RATE as f32 * TAU;
        let wet = f.step(noise.next(), 1900.0 - 1200.0 * (t * 12.0).min(1.0), 0.8)[1];
        phase.sin() * 0.8 * (-t * fall).exp() + wet * crack * (-t * 38.0).exp()
    })
}

fn bank() -> &'static Bank {
    static BANK: OnceLock<Bank> = OnceLock::new();
    BANK.get_or_init(|| Bank {
        swing: air(0.24, 0.07, 22.0, 500.0, 2600.0, 0.7, 11),
        swing_foe: air(0.28, 0.09, 18.0, 350.0, 1700.0, 0.7, 12),
        hit: thump(0.22, 190.0, 70.0, 20.0, 1.3, 13),
        kill: thump(0.5, 170.0, 42.0, 9.0, 1.5, 14),
        hurt: thump(0.3, 130.0, 55.0, 14.0, 0.8, 15),
        clang: steel(0.5, 910.0, 9.0, 0.5, 16),
        dash: air(0.3, 0.05, 14.0, 250.0, 1300.0, 1.0, 17),
        whirl: {
            // the blade comes round twice
            let (mut noise, mut f) = (Noise(18), Filter::default());
            make(0.62, |t| {
                let round = 0.5 - 0.5 * (t / 0.25 * TAU).cos();
                let s = (t / 0.06).min(1.0) * (1.0 - t / 0.62) * (0.25 + 0.75 * round);
                f.step(noise.next(), 500.0 + 2000.0 * round, 0.6)[1] * s * 1.3
            })
        },
        gale: {
            // a breath let go, that runs off into the distance
            let (mut noise, mut f, mut g) = (Noise(19), Filter::default(), Filter::default());
            make(1.1, |t| {
                let s = swell(t, 0.08, 3.6);
                let white = noise.next();
                f.step(white, 280.0 + 900.0 * s, 0.5)[1] * s * 1.5 + g.step(white, 4200.0, 1.2)[1] * s * s * 0.35
            })
        },
        guard: {
            let mut noise = Noise(20);
            make(0.16, |t| (t * 1500.0 * TAU).sin() * 0.16 * (-t * 45.0).exp() + noise.next() * 0.12 * (-t * 90.0).exp())
        },
        parry: steel(0.95, 1320.0, 4.2, 0.9, 21),
        refused: make(0.12, |t| (t * 150.0 * TAU).sin() * 0.4 * (-t * 40.0).exp()),
        tick: make(0.05, |t| (t * 1250.0 * TAU).sin() * 0.3 * (-t * 110.0).exp()),
        take: make(0.2, |t| ((t * 660.0 * TAU).sin() + 0.6 * (t * 990.0 * TAU).sin()) * 0.3 * (-t * 24.0).exp()),
        step: {
            let (mut noise, mut f) = (Noise(22), Filter::default());
            make(0.11, |t| f.step(noise.next(), 1500.0, 1.2)[1] * swell(t, 0.025, 45.0) * 0.5)
        },
    })
}

/// Follows the fight and plays what happens in it.
pub struct Sounds {
    /// `Game::ticks` up to which everything has been heard.
    heard: u64,
    music: Option<PathBuf>,
    /// Where the player was, and px run since the last footstep.
    was: Option<[f32; 2]>,
    run: f32,
    noise: Noise,
}

impl Sounds {
    pub fn new() -> Sounds {
        let music = ["ogg", "mp3", "flac", "wav"].map(|e| PathBuf::from(format!("music/field.{e}"))).into_iter().find(|f| files::is_file(f));
        Sounds { heard: 0, music, was: None, run: 0.0, noise: Noise(77) }
    }

    pub fn frame(&mut self, game: &Game, scene: &Scene, sound: &mut Sound, cam_angle: f32, hud: &mut Hud) {
        let b = bank();
        let ear = game.focus();
        // in the options nothing is quieter, so that one hears what one sets
        let dim = if matches!(hud.screen, Screen::Playing | Screen::Options) { 1.0 } else { IN_MENU };
        let set = &hud.settings;
        sound.volume(set.master * set.master);
        if std::mem::take(&mut hud.unmute) {
            sound.mute(false);
        }
        hud.muted = sound.muted();
        let fight = Settings::gain(set.effects);
        sound.weather(scene, ear, WEATHER * dim * Settings::gain(set.weather));
        if let Some(file) = &self.music {
            sound.music(file, MUSIC * dim * Settings::gain(set.music));
        }
        for (clip, asked) in [(&b.tick, &mut hud.ticks), (&b.take, &mut hud.takes)] {
            if std::mem::take(asked) > 0 {
                sound.play(clip, 0.5 * fight, 0.0, 1.0);
            }
        }

        let right = screen_to_world([1.0, 0.0], cam_angle);
        // a little different each time, or the same blow again and again sounds like a machine
        let mut say = |clip: &Clip, gain: f32, at: [f32; 2]| {
            let d = [at[0] - ear[0], at[1] - ear[1]];
            let far = (d[0] * d[0] + d[1] * d[1]).sqrt();
            let near = (1.0 - far / FAR).clamp(0.0, 1.0);
            sound.play(clip, fight * gain * near * near * (1.0 + 0.12 * self.noise.next()), (d[0] * right[0] + d[1] * right[1]) / SIDE, 1.0 + 0.07 * self.noise.next());
        };
        let me = game.player;
        let place = |i: usize| game.actors.get(i).map_or(ear, |a| a.pos);
        for e in game.events.iter().filter(|e| e.tick > self.heard) {
            match e.what {
                // the whirl has its own
                What::Swing { by } if game.actors.get(by).is_some_and(|a| a.state == State::Whirl) => {}
                What::Swing { by } => say(if by == me { &b.swing } else { &b.swing_foe }, 0.55, place(by)),
                What::Hit { on, died, .. } if on == me => say(if died { &b.kill } else { &b.hurt }, 0.6, place(on)),
                What::Hit { on, died, .. } => say(if died { &b.kill } else { &b.hit }, 0.5, place(on)),
                What::Clang { by, .. } => say(&b.clang, 0.35, place(by)),
                What::Dash { by } => say(&b.dash, 0.6, place(by)),
                What::Whirl { by } => say(&b.whirl, 0.75, place(by)),
                What::Gale { by } => say(&b.gale, 0.65, place(by)),
                What::Guard { by } => say(&b.guard, 0.6, place(by)),
                What::Parry { by, .. } => say(&b.parry, 0.6, place(by)),
                What::Refused { by } => say(&b.refused, 0.6, place(by)),
            }
        }
        self.heard = game.ticks;

        if let Some(p) = game.actors.get(me) {
            let was = self.was.replace(p.pos).unwrap_or(p.pos);
            if p.state == State::Run {
                self.run += ((p.pos[0] - was[0]).powi(2) + (p.pos[1] - was[1]).powi(2)).sqrt();
                if self.run > STRIDE {
                    self.run = 0.0;
                    say(&b.step, 0.4, p.pos);
                }
            } else {
                // the first step comes soon after setting off
                self.run = STRIDE * 0.6;
            }
        }
    }
}
