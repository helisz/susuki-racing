// Digital Empire and the original combat bank, played by the same Susuki mixer on all targets.
use crate::audio::{EFFECTS_GAIN, MASTER_GAIN, MUSIC, MUSIC_GAIN, SOUNDS};
use rodio::{Decoder, Source};
use std::io::Cursor;
use susuki::sound::{Clip, Sound, RATE};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channel {
    Master,
    Music,
    Effects,
}

pub struct Player {
    mixer: Sound,
    bank: Vec<(&'static str, Clip, f32)>,
    enabled: bool,
    levels: [f32; 3],
}

impl Player {
    pub fn new() -> Self {
        let bank = SOUNDS
            .iter()
            .map(|&(name, data)| {
                let source = Decoder::new(Cursor::new(data)).expect("embedded combat WAV");
                assert_eq!(source.channels().get(), 1);
                // Voice steps through the original 48 kHz samples at the mixer's rate.
                let step = source.sample_rate().get() as f32 / RATE as f32;
                (name, source.collect::<Vec<_>>().into(), step)
            })
            .collect();
        let mut mixer = Sound::default();
        mixer.volume(MASTER_GAIN);
        Self {
            mixer,
            levels: [
                MASTER_GAIN,
                MUSIC_GAIN / MASTER_GAIN,
                EFFECTS_GAIN / MASTER_GAIN,
            ],
            bank,
            enabled: true,
        }
    }
    pub fn open(&mut self) {
        self.mixer.open();
        self.track();
    }
    pub fn level(&self, channel: Channel) -> f32 {
        self.levels[channel as usize]
    }
    pub fn set_level(&mut self, channel: Channel, value: f32) {
        self.levels[channel as usize] = value.clamp(0., 1.);
        match channel {
            Channel::Master => self.mixer.volume(self.level(channel)),
            Channel::Music => {
                self.enabled = true;
                self.track();
            }
            Channel::Effects => {}
        }
    }
    pub fn music_enabled(&self) -> bool {
        self.enabled
    }
    fn track(&mut self) {
        let level = if self.enabled {
            self.level(Channel::Music)
        } else {
            0.
        };
        self.mixer
            .music_embedded("Digital Empire.mp3", MUSIC, level);
    }
    pub fn tick(&mut self, dt: f32) {
        self.mixer.tick(dt);
    }
    pub fn toggle(&mut self) {
        self.enabled = !self.enabled;
        self.track();
    }
    pub fn play(&self, cue: &str) {
        if let Some((_, clip, step)) = self.bank.iter().find(|(name, _, _)| *name == cue) {
            self.mixer
                .play(clip, self.level(Channel::Effects), 0., *step);
        }
    }

    // The six district consoles used to play these triangle tones in Web Audio.
    pub fn console(&self, zone: usize) {
        let notes: &[&[f32]] = &[
            &[247., 330., 494., 659., 494., 330.],
            &[880., 1320.],
            &[110., 147.],
            &[330., 440., 554., 660., 880.],
            &[784., 988., 1175.],
            &[523., 784.],
        ];
        let length = if zone == 2 { 2.3 } else { 0.68 };
        let mut clip = vec![
            0.;
            ((length + (notes[zone].len() - 1) as f32 * 0.14) * RATE as f32).ceil()
                as usize
        ];
        for (i, &hz) in notes[zone].iter().enumerate() {
            let offset = if zone == 2 {
                0
            } else {
                (i as f32 * 0.14 * RATE as f32) as usize
            };
            for (j, v) in clip[offset..].iter_mut().enumerate() {
                let t = j as f32 / RATE as f32;
                if t >= length {
                    break;
                }
                let amp =
                    (t / 0.035).min(1.) * (-6.1 * (t - 0.035).max(0.) / (length - 0.035)).exp();
                *v += 0.045 * amp * (1. - 4. * ((hz * t).fract() - 0.5).abs());
            }
        }
        self.mixer
            .play(&clip.into(), self.level(Channel::Effects), 0., 1.);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_mix_and_music_toggle() {
        let mut p = Player::new();
        p.mixer.record();
        p.track();
        let run = |p: &mut Player, frames: usize| {
            for _ in 0..frames {
                p.tick(1. / 60.);
                p.mixer.advance(1. / 60.);
            }
        };
        run(&mut p, 120);
        p.toggle();
        run(&mut p, 240);
        p.play("kick");
        run(&mut p, 30);
        let path =
            std::env::temp_dir().join(format!("rainstrike-audio-{}.wav", std::process::id()));
        p.mixer.save(&path).unwrap();
        let samples = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        let peak = |a: usize, b: usize| {
            samples[44 + 4 * a..44 + 4 * b]
                .chunks_exact(2)
                .map(|w| i16::from_le_bytes([w[0], w[1]]).unsigned_abs())
                .max()
                .unwrap()
        };
        let hz = RATE as usize;
        assert!(peak(hz, 2 * hz) > 100);
        assert!(peak(5 * hz, 6 * hz) < 50);
        assert!(peak(6 * hz, 6 * hz + hz / 2) > 100);
    }
}
