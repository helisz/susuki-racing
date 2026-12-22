//! Quiet sounds, made here from tones and noise: footsteps in grass, a lantern catching, and the end.

use crate::game::{End, Game};
use std::f32::consts::TAU;
use susuki::scene::Scene;
use susuki::sound::{Clip, Filter, Noise, Sound, RATE};

/// Px between two footsteps.
const STRIDE: f32 = 24.0;

/// A clip from a function of the time in seconds, its ends eased so that nothing clicks.
fn make(secs: f32, mut f: impl FnMut(f32) -> f32) -> Clip {
    let n = (secs * RATE as f32) as usize;
    (0..n).map(|i| (f(i as f32 / RATE as f32) * (i as f32 / 60.0).min((n - i) as f32 / 400.0).min(1.0)).clamp(-1.0, 1.0)).collect()
}

/// Soft bells: when each starts, and its pitch.
fn bells(secs: f32, notes: &[(f32, f32)]) -> Clip {
    let one = |t: f32, hz: f32| ((t * hz * TAU).sin() + 0.3 * (t * hz * 2.76 * TAU).sin() * (-t * 6.0).exp()) * 0.22 * (-t * 2.6).exp();
    make(secs, |t| notes.iter().filter(|n| t >= n.0).map(|n| one(t - n.0, n.1)).sum())
}

pub struct Sounds {
    step: Clip,
    light: Clip,
    won: Clip,
    lost: Clip,
    was: [f32; 2],
    walked: f32,
    lit: usize,
    ended: bool,
    noise: Noise,
}

impl Sounds {
    pub fn new(game: &Game) -> Sounds {
        let (mut noise, mut f) = (Noise(22), Filter::default());
        Sounds {
            step: make(0.12, |t| f.step(noise.next(), 1300.0, 1.2)[1] * (t / 0.03).min(1.0) * (-t * 34.0).exp() * 0.5),
            light: bells(1.6, &[(0.0, 523.0), (0.11, 784.0)]),
            won: bells(3.0, &[(0.0, 392.0), (0.25, 523.0), (0.5, 659.0), (0.75, 784.0)]),
            lost: bells(3.0, &[(0.0, 330.0), (0.5, 262.0), (1.0, 196.0)]),
            was: game.pos,
            walked: STRIDE * 0.6,
            lit: 0,
            ended: false,
            noise: Noise(77),
        }
    }

    pub fn frame(&mut self, game: &Game, scene: &Scene, sound: &mut Sound) {
        sound.weather(scene, game.pos, 0.6);
        if game.walking {
            self.walked += crate::meadow::dist(game.pos, self.was);
            if self.walked > STRIDE {
                self.walked = 0.0;
                sound.play(&self.step, 0.35, 0.0, 1.0 + 0.08 * self.noise.next());
            }
        }
        self.was = game.pos;
        if game.lit() > self.lit {
            self.lit = game.lit();
            sound.play(&self.light, 0.5, 0.0, 1.0);
        }
        if let (Some(end), false) = (game.end, self.ended) {
            self.ended = true;
            sound.play(if end == End::Won { &self.won } else { &self.lost }, 0.6, 0.0, 1.0);
        }
    }
}
