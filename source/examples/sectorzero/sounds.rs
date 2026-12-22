//! What Sector Zero sounds like. Every effect is made here from noise and a few tones when the game starts, so
//! there are no sound files to load; `music/sectorzero.ogg` (or .mp3, .flac, .wav) plays if it exists.

use crate::game::{Foe, Game, PickKind, WeaponKind, What};
use susuki::scene::screen_to_world;
use crate::hud::{Hud, Screen};
use crate::settings::Settings;
use std::f32::consts::TAU;
use std::path::PathBuf;
use std::sync::OnceLock;
use susuki::files;
use susuki::scene::Scene;
use susuki::sound::{Clip, Filter, Noise, Sound, RATE};

const MUSIC: f32 = 0.45;
const IN_MENU: f32 = 0.5;
/// Px from the middle of the picture at which a sound is all on one side, and at which it can no longer be heard.
const SIDE: f32 = 220.0;
const FAR: f32 = 480.0;

struct Bank {
    pistol: Clip,
    shotgun: Clip,
    rifle: Clip,
    rocket: Clip,
    explode: Clip,
    hit: Clip,
    kill: Clip,
    hurt: Clip,
    down: Clip,
    pickup: Clip,
    dash: Clip,
    switch: Clip,
    empty: Clip,
    wave: Clip,
    cleared: Clip,
    acid: Clip,
    breakp: Clip,
    tick: Clip,
    take: Clip,
}

/// Makes a clip from a function of the time in seconds. The ends are eased so that nothing clicks.
fn make(secs: f32, mut f: impl FnMut(f32) -> f32) -> Clip {
    let n = (secs * RATE as f32) as usize;
    (0..n)
        .map(|i| {
            let edge = (i as f32 / 40.0).min((n - i) as f32 / 300.0).min(1.0);
            (f(i as f32 / RATE as f32) * edge).clamp(-1.0, 1.0)
        })
        .collect()
}

/// Rises from 0 to 1 at `at` and falls away at `fall` a second.
fn swell(t: f32, at: f32, fall: f32) -> f32 {
    if t < at {
        (t / at).powi(2)
    } else {
        (-(t - at) * fall).exp()
    }
}

/// A gunshot: a crack of filtered noise over a short low thump.
fn bang(secs: f32, low: f32, high: f32, fall: f32, seed: u32) -> Clip {
    let (mut noise, mut f) = (Noise(seed), Filter::default());
    make(secs, |t| {
        let s = (-t * fall).exp();
        let crack = f.step(noise.next(), low + (high - low) * s, 0.7)[1] * s * 1.5;
        let body = (t * (low * 0.35) * TAU).sin() * 0.45 * (-t * fall * 1.4).exp();
        crack + body
    })
}

/// Air cut by something moving: noise round a pitch that climbs to `high` and drops again.
fn air(secs: f32, at: f32, fall: f32, low: f32, high: f32, damp: f32, seed: u32) -> Clip {
    let (mut noise, mut f) = (Noise(seed), Filter::default());
    make(secs, |t| {
        let s = swell(t, at, fall);
        f.step(noise.next(), low + (high - low) * s, damp)[1] * s
    })
}

/// A thump that drops in pitch, and a short wet crack.
fn thump(secs: f32, from: f32, to: f32, fall: f32, crack: f32, seed: u32) -> Clip {
    let (mut noise, mut f, mut phase) = (Noise(seed), Filter::default(), 0.0f32);
    make(secs, |t| {
        phase += (to + (from - to) * (-t * 28.0).exp()) / RATE as f32 * TAU;
        let wet = f.step(noise.next(), 1900.0 - 1200.0 * (t * 12.0).min(1.0), 0.8)[1];
        phase.sin() * 0.8 * (-t * fall).exp() + wet * crack * (-t * 38.0).exp()
    })
}

fn tones(secs: f32, parts: &[(f32, f32, f32)], seed: u32) -> Clip {
    let mut noise = Noise(seed);
    make(secs, |t| {
        let mut s = 0.0;
        for (hz, amp, fall) in parts {
            s += (t * hz * TAU).sin() * amp * (-t * fall).exp();
        }
        s + noise.next() * 0.04 * (-t * 60.0).exp()
    })
}

/// Two clips laid over each other: `a + b * b_gain`, then the gain of the sum.
fn mix(a: &Clip, b: &Clip, b_gain: f32, gain: f32) -> Clip {
    a.iter().zip(b.iter()).map(|(x, y)| ((x + y * b_gain) * gain).clamp(-1.0, 1.0)).collect::<Vec<f32>>().into()
}

fn bank() -> &'static Bank {
    static BANK: OnceLock<Bank> = OnceLock::new();
    BANK.get_or_init(|| Bank {
        pistol: bang(0.14, 620.0, 2700.0, 42.0, 11),
        shotgun: {
            let tail = thump(0.38, 150.0, 52.0, 13.0, 0.9, 112);
            mix(&bang(0.38, 300.0, 1500.0, 15.0, 12), &tail, 0.7, 0.8)
        },
        rifle: bang(0.09, 820.0, 3400.0, 56.0, 13),
        rocket: {
            let tail = thump(0.46, 160.0, 50.0, 9.0, 0.5, 114);
            mix(&air(0.46, 0.04, 8.0, 200.0, 1300.0, 0.8, 14), &tail, 0.5, 0.8)
        },
        explode: {
            let roar = air(0.72, 0.03, 6.0, 80.0, 600.0, 0.7, 115);
            mix(&thump(0.72, 120.0, 34.0, 6.5, 1.5, 15), &roar, 1.1, 1.0)
        },
        hit: thump(0.11, 320.0, 140.0, 38.0, 0.7, 16),
        kill: thump(0.34, 190.0, 50.0, 11.0, 1.7, 17),
        hurt: thump(0.26, 150.0, 58.0, 15.0, 0.9, 18),
        down: thump(0.8, 110.0, 30.0, 5.5, 1.1, 19),
        pickup: tones(0.15, &[(660.0, 0.35, 18.0), (990.0, 0.3, 22.0)], 20),
        dash: air(0.28, 0.04, 12.0, 260.0, 1300.0, 1.0, 21),
        switch: tones(0.07, &[(420.0, 0.35, 70.0), (640.0, 0.22, 90.0)], 22),
        empty: tones(0.08, &[(190.0, 0.4, 70.0)], 23),
        wave: tones(0.75, &[(110.0, 0.45, 5.0), (165.0, 0.32, 6.0), (220.0, 0.2, 7.5)], 24),
        cleared: tones(1.0, &[(330.0, 0.32, 4.0), (440.0, 0.3, 4.5), (660.0, 0.26, 5.5), (880.0, 0.16, 6.5)], 25),
        acid: air(0.26, 0.025, 14.0, 500.0, 1900.0, 0.7, 26),
        breakp: thump(0.28, 220.0, 80.0, 17.0, 1.0, 27),
        tick: tones(0.05, &[(1250.0, 0.3, 110.0)], 28),
        take: tones(0.2, &[(660.0, 0.3, 24.0), (990.0, 0.2, 28.0)], 29),
    })
}

/// Listens to what the game did and plays it, panned from where it happened.
pub struct Sounds {
    heard: u64,
    music: Option<PathBuf>,
    noise: Noise,
}

impl Sounds {
    pub fn new() -> Sounds {
        let music = ["ogg", "mp3", "flac", "wav"].map(|e| PathBuf::from(format!("music/sectorzero.{e}"))).into_iter().find(|f| files::is_file(f));
        Sounds { heard: 0, music, noise: Noise(77) }
    }

    pub fn frame(&mut self, game: &Game, _scene: &Scene, sound: &mut Sound, cam_angle: f32, hud: &mut Hud) {
        let b = bank();
        let set = &hud.settings;
        let dim = if matches!(hud.screen, Screen::Playing | Screen::Options) { 1.0 } else { IN_MENU };
        sound.volume(set.master * set.master);
        if std::mem::take(&mut hud.unmute) {
            sound.mute(false);
        }
        hud.muted = sound.muted();
        let fight = Settings::gain(set.effects);
        if let Some(file) = &self.music {
            sound.music(file, MUSIC * dim * Settings::gain(set.master));
        }
        for (clip, asked) in [(&b.tick, &mut hud.ticks), (&b.take, &mut hud.takes)] {
            if std::mem::take(asked) > 0 {
                sound.play(clip, 0.5 * fight, 0.0, 1.0);
            }
        }
        let ear = game.focus();
        let right = screen_to_world([1.0, 0.0], cam_angle);
        let mut say = |clip: &Clip, gain: f32, at: [f32; 2]| {
            let d = [at[0] - ear[0], at[1] - ear[1]];
            let far = (d[0] * d[0] + d[1] * d[1]).sqrt();
            let near = (1.0 - far / FAR).clamp(0.15, 1.0);
            sound.play(clip, fight * gain * near * near * (1.0 + 0.1 * self.noise.next()), (d[0] * right[0] + d[1] * right[1]) / SIDE, 1.0 + 0.06 * self.noise.next());
        };
        for e in game.events.iter().filter(|e| e.tick > self.heard) {
            match e.what {
                What::Shoot(WeaponKind::Pistol, at) => say(&b.pistol, 0.5, at),
                What::Shoot(WeaponKind::Shotgun, at) => say(&b.shotgun, 0.85, at),
                What::Shoot(WeaponKind::Rifle, at) => say(&b.rifle, 0.4, at),
                What::Shoot(WeaponKind::Rocket, at) => say(&b.rocket, 0.8, at),
                What::Empty(at) => say(&b.empty, 0.5, at),
                What::Hit(at) => say(&b.hit, 0.35, at),
                What::Kill(at, foe) => say(&b.kill, if foe == Foe::Brute || foe == Foe::Spawner { 0.8 } else { 0.55 }, at),
                What::Hurt(at) => say(&b.hurt, 0.75, at),
                What::Down(at) => say(&b.down, 0.9, at),
                What::Explode(at) => say(&b.explode, 1.0, at),
                What::Pickup(kind, at) => {
                    let gain = if kind == PickKind::Coin { 0.4 } else { 0.65 };
                    say(&b.pickup, gain, at)
                }
                What::Wave(n) => say(&b.wave, 0.55 + 0.04 * (n.min(3) as f32), ear),
                What::Cleared => say(&b.cleared, 0.7, ear),
                What::Dash(at) => say(&b.dash, 0.55, at),
                What::Switch(kind) => say(&b.switch, if kind == WeaponKind::Rocket { 0.55 } else { 0.4 }, ear),
                What::Break(at) => say(&b.breakp, 0.7, at),
                What::Acid(at) => say(&b.acid, 0.45, at),
            }
        }
        self.heard = self.heard.max(game.ticks);
    }
}
