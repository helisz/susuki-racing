//! Sound: short clips placed left and right, one looping piece of music, and the scene's weather (wind that rises
//! and falls with the same gusts the grass bends in, and rain), which is made as it plays and needs no files.
//!
//! A game gets a `Sound` every frame through `app::Play::sound`. Until the first key or click there is no sound at
//! all: a browser allows none before that. `--wav FILE` with `--bench` writes what would have been heard to a file,
//! so a run can be checked without playing anything.
//!
//! When no frame has been drawn for a moment (a browser tab in the background) everything fades out and waits.

use crate::cinematic::Sequence;
use crate::files;
use crate::scene::Scene;
use rodio::mixer::{mixer, Mixer, MixerSource};
use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, SampleRate, Source};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

/// Samples a second of clips, and of everything mixed here.
pub const RATE: u32 = 44_100;
const STEREO: ChannelCount = ChannelCount::new(2).unwrap();
const HZ: SampleRate = SampleRate::new(RATE).unwrap();
/// Clips that may play at once; one more is dropped.
const VOICES: usize = 24;
/// Samples without a new frame after which everything falls silent.
const PATIENCE: u32 = RATE * 2 / 5;

/// A short sound: one channel at `RATE`, -1 to 1.
pub type Clip = Arc<[f32]>;

/// Numbers the game sets and the sound thread reads.
#[derive(Default)]
struct Dials {
    wind: Dial,
    gust: Dial,
    rain: Dial,
    master: Dial,
    /// Samples mixed since the last frame was drawn.
    since: AtomicU32,
}

#[derive(Default)]
struct Dial(AtomicU32);
impl Dial {
    fn set(&self, v: f32) {
        self.0.store(v.to_bits(), Relaxed);
    }
    fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Relaxed))
    }
}

pub struct Sound {
    mixer: Mixer,
    dials: Arc<Dials>,
    /// What comes out of the mixer, until a device takes it.
    out: Option<Master>,
    device: Option<MixerDeviceSink>,
    /// A device was asked for and there is none: do not ask again every key press.
    failed: bool,
    muted: bool,
    volume: f32,
    /// The piece of music asked for, the player it runs in, and how loud it is and should be.
    music: Option<(PathBuf, Option<Player>)>,
    level: f32,
    want: f32,
    /// One clone for every clip playing.
    voices: Arc<()>,
    score: Option<Arc<ScoreClock>>,
}

impl Default for Sound {
    fn default() -> Self {
        let (mixer, inner) = mixer(STEREO, HZ);
        let dials = Arc::new(Dials::default());
        dials.master.set(1.0);
        mixer.add(Weather::new(dials.clone()));
        let out = Master { inner, dials: dials.clone(), gain: 0.0, n: 0, held: None };
        Sound { mixer, dials, out: Some(out), device: None, failed: false, muted: false, volume: 1.0, music: None, level: 0.0, want: 0.0, voices: Arc::new(()), score: None }
    }
}

impl Sound {
    /// Starts playing on the computer's sound device. In a browser this only works once the page has been clicked or
    /// typed in, so it is called at every press until it has worked.
    pub fn open(&mut self) {
        if self.device.is_some() || self.failed {
            return;
        }
        match DeviceSinkBuilder::open_default_sink() {
            Ok(mut device) => {
                device.log_on_drop(false);
                if let Some(out) = self.out.take() {
                    device.mixer().add(out);
                }
                self.device = Some(device);
            }
            // a computer without sound plays the game all the same
            Err(_) => self.failed = true,
        }
    }

    /// Anything asked to play is heard, or written by `--wav`.
    fn on(&self, recording: bool) -> bool {
        self.device.is_some() || recording
    }

    /// Plays a clip. `gain` 1 is as it is, `pan` runs from -1 (left) to 1 (right), `speed` 2 is an octave up.
    pub fn play(&self, clip: &Clip, gain: f32, pan: f32, speed: f32) {
        if !self.on(self.recording()) || gain < 0.004 || Arc::strong_count(&self.voices) > VOICES {
            return;
        }
        let turn = (pan.clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        let gains = [turn.cos() * gain * 1.2, turn.sin() * gain * 1.2];
        self.mixer.add(Voice { clip: clip.clone(), at: 0.0, speed: speed.max(0.05) as f64, gains, right: false, _count: self.voices.clone() });
    }

    /// One score follows the active sequence. Disconnect it on exit, pause or
    /// explicit seek. Recreating the source makes even short seeks exact.
    pub(crate) fn sync_score(&mut self, sequence: Option<&mut Sequence>, pace: f32) {
        if !self.on(self.recording()) { return; }
        let Some((pcm, time, seek)) = sequence.filter(|_| pace > 0.).and_then(Sequence::score) else {
            self.stop_score();
            return;
        };
        if seek { self.stop_score(); }
        let at = time * RATE as f64;
        if at >= (pcm.len() / 4) as f64 {
            self.stop_score();
            return;
        }
        let target = at.round() as u32;
        if let Some(clock) = &self.score {
            clock.pace.set(pace);
            clock.target.store(target, Relaxed);
        } else {
            let clock = Arc::new(ScoreClock { target: AtomicU32::new(target), pace: Dial::default() });
            clock.pace.set(pace);
            self.mixer.add(Score { pcm, clock: clock.clone(), at, last: target, right: false });
            self.score = Some(clock);
        }
    }

    fn stop_score(&mut self) {
        if let Some(clock) = self.score.take() { clock.target.store(STOP, Relaxed); }
    }

    /// Sets the weather's sound from the scene: its wind, with the gust that is passing `at` (a place in the world)
    /// right now, and its rain. `level` is how loud, 0 for none.
    pub fn weather(&self, scene: &Scene, at: [f32; 2], level: f32) {
        self.dials.wind.set(scene.wind.strength.clamp(0.0, 1.0) * level);
        self.dials.gust.set(scene.gust(at));
        self.dials.rain.set(scene.weather.rain.clamp(0.0, 1.0) * level);
    }

    /// Keeps this piece of music playing round and round at this loudness; the same file again only changes how
    /// loud. It may be mp3, ogg, flac or wav. Changes of loudness are gradual.
    pub fn music(&mut self, file: &Path, level: f32) {
        self.music_from(file, level, || files::read(file));
    }

    /// Like music(), for a track embedded in the executable. The name identifies the track.
    pub fn music_embedded(&mut self, name: &str, data: &'static [u8], level: f32) {
        self.music_from(Path::new(name), level, || Ok(data.to_vec()));
    }

    fn music_from(&mut self, file: &Path, level: f32, read: impl FnOnce() -> Result<Vec<u8>, String>) {
        self.want = level.max(0.0);
        if self.music.as_ref().is_none_or(|(now, _)| now != file) {
            self.music = Some((file.to_path_buf(), None));
            self.level = 0.0;
        }
        if !self.on(self.recording()) {
            return;
        }
        if let Some((file, player @ None)) = &mut self.music {
            let new = Player::connect_new(&self.mixer);
            new.set_volume(0.0);
            match read().and_then(|bytes| Decoder::new_looped(Cursor::new(bytes)).map_err(|e| format!("{}: {e}", file.display()))) {
                Ok(song) => new.append(song),
                Err(e) => eprintln!("no music: {e}"),
            }
            *player = Some(new);
        }
    }

    pub fn muted(&self) -> bool {
        self.muted
    }

    pub fn mute(&mut self, muted: bool) {
        self.muted = muted;
        self.dials.master.set(if muted { 0.0 } else { self.volume });
    }

    /// How loud everything together is, 0 to 1.
    pub fn volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.mute(self.muted);
    }

    /// Called once for every frame drawn.
    pub fn tick(&mut self, dt: f32) {
        self.dials.since.store(0, Relaxed);
        self.level += (self.want - self.level) * (dt * 1.5).min(1.0);
        if let Some((_, Some(player))) = &self.music {
            player.set_volume(self.level);
        }
    }

    fn recording(&self) -> bool {
        self.out.as_ref().is_some_and(|out| out.held.is_some())
    }

    /// From now on what is mixed is kept for `save` instead of being played.
    pub fn record(&mut self) {
        if let Some(out) = &mut self.out {
            out.held = Some(Vec::new());
        }
    }

    /// Mixes the next `secs` of a recording.
    pub fn advance(&mut self, secs: f32) {
        if let Some(out) = &mut self.out {
            if let Some(mut held) = out.held.take() {
                let n = (secs * RATE as f32).round() as usize * 2;
                held.extend(out.by_ref().take(n));
                out.held = Some(held);
            }
        }
    }

    /// Writes the recording as a 16 bit stereo WAV.
    pub fn save(&self, to: &Path) -> Result<(), String> {
        let held = self.out.as_ref().and_then(|out| out.held.as_ref()).ok_or("nothing was recorded")?;
        let bytes = held.len() as u32 * 2;
        let mut wav = Vec::with_capacity(bytes as usize + 44);
        wav.extend(b"RIFF");
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend(1u16.to_le_bytes());
        wav.extend(2u16.to_le_bytes());
        wav.extend(RATE.to_le_bytes());
        wav.extend((RATE * 4).to_le_bytes());
        wav.extend(4u16.to_le_bytes());
        wav.extend(16u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        wav.extend(held.iter().flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
        std::fs::write(to, wav).map_err(|e| format!("{}: {e}", to.display()))
    }
}

const STOP: u32 = u32::MAX;

struct ScoreClock {
    target: AtomicU32,
    pace: Dial,
}

struct Score {
    pcm: &'static [u8],
    clock: Arc<ScoreClock>,
    at: f64,
    last: u32,
    right: bool,
}

impl Iterator for Score {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if !self.right {
            let target = self.clock.target.load(Relaxed);
            if target == STOP { return None; }
            // Only correct drift on a new picture. A stalled window must not
            // replay the same stretch of music while the mixer keeps running.
            if target != self.last && (self.at - target as f64).abs() > RATE as f64 / 10. {
                self.at = target as f64;
            }
            self.last = target;
        }
        let sample = |frame: usize| {
            if frame >= self.pcm.len() / 4 { return 0.; }
            let i = frame * 4 + usize::from(self.right) * 2;
            i16::from_le_bytes([self.pcm[i], self.pcm[i + 1]]) as f32 / 32768.
        };
        let (i, part) = (self.at as usize, self.at.fract() as f32);
        let a = sample(i);
        let out = if part == 0. { a } else { a + (sample(i + 1) - a) * part };
        if self.right { self.at += self.clock.pace.get() as f64; }
        self.right = !self.right;
        Some(out)
    }
}

/// A clip on its way out.
struct Voice {
    clip: Clip,
    at: f64,
    speed: f64,
    gains: [f32; 2],
    right: bool,
    _count: Arc<()>,
}

impl Iterator for Voice {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let (i, part) = (self.at as usize, self.at.fract() as f32);
        let a = *self.clip.get(i)?;
        let b = self.clip.get(i + 1).copied().unwrap_or(0.0);
        let out = (a + (b - a) * part) * self.gains[self.right as usize];
        if self.right {
            self.at += self.speed;
        }
        self.right = !self.right;
        Some(out)
    }
}

/// Everything mixed, on its way to the device: loudness, the fade when frames stop coming, and a soft ceiling.
struct Master {
    inner: MixerSource,
    dials: Arc<Dials>,
    gain: f32,
    n: u32,
    held: Option<Vec<f32>>,
}

impl Iterator for Master {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        // both channels of a moment get the same gain
        if self.n % 2 == 0 {
            let waited = self.dials.since.fetch_add(1, Relaxed);
            let want = if waited > PATIENCE { 0.0 } else { self.dials.master.get() };
            self.gain += (want - self.gain) * 0.0008;
            if waited > PATIENCE * 3 {
                // long silent: what is playing waits where it is
                self.dials.since.store(PATIENCE * 3, Relaxed);
                self.n = 1;
                return Some(0.0);
            }
        }
        self.n = (self.n + 1) % 2;
        let v = self.inner.next().unwrap_or(0.0) * self.gain;
        // straight up to about half, then bending so that it never reaches 1
        Some(if v.abs() < 0.5 { v } else { v.signum() * (0.5 + 0.5 * ((v.abs() - 0.5) / 0.5).tanh()) })
    }
}

/// A filter that gives the low, middle and high part of a sound around one pitch.
#[derive(Clone, Copy, Default)]
pub struct Filter {
    low: f32,
    band: f32,
}

impl Filter {
    /// `hz` is the pitch, `damp` how broad it is: 2 is broad, 0.1 rings. Returns low, band and high.
    pub fn step(&mut self, x: f32, hz: f32, damp: f32) -> [f32; 3] {
        let g = (std::f32::consts::PI * hz.clamp(10.0, RATE as f32 * 0.45) / RATE as f32).tan();
        let high = (x - (damp + g) * self.band - self.low) / (1.0 + g * (g + damp));
        let band = g * high + self.band;
        let low = g * band + self.low;
        self.band = g * high + band;
        self.low = g * band + low;
        [low, band, high]
    }
}

/// White noise, and anything else that needs a random number.
#[derive(Clone, Copy)]
pub struct Noise(pub u32);

impl Noise {
    /// -1 to 1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

/// A drop that has just landed: a short ping that dies away.
#[derive(Clone, Copy, Default)]
struct Drop {
    phase: f32,
    step: f32,
    gain: f32,
    pan: f32,
}

/// Wind and rain without end.
struct Weather {
    dials: Arc<Dials>,
    noise: Noise,
    /// Eased copies of the dials, so that nothing jumps.
    wind: f32,
    gust: f32,
    rain: f32,
    /// For each side: the wind's body, its whistle, the rustle of leaves, the rain's hiss.
    sides: [[Filter; 4]; 2],
    /// Slow wandering of each side's pitch, so that left and right are not one sound.
    drift: [f32; 2],
    drops: [Drop; 12],
    right: Option<f32>,
}

impl Weather {
    fn new(dials: Arc<Dials>) -> Weather {
        Weather { dials, noise: Noise(0x2545_F491), wind: 0.0, gust: 0.0, rain: 0.0, sides: Default::default(), drift: [0.0; 2], drops: Default::default(), right: None }
    }
}

impl Iterator for Weather {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        for (now, dial) in [(&mut self.wind, &self.dials.wind), (&mut self.gust, &self.dials.gust), (&mut self.rain, &self.dials.rain)] {
            *now += (dial.get() - *now) * 0.00012;
        }
        let (wind, gust, rain) = (self.wind, self.gust, self.rain);
        let mut out = [0.0f32; 2];
        if wind > 0.001 || rain > 0.001 {
            for (side, out) in out.iter_mut().enumerate() {
                let white = self.noise.next();
                self.drift[side] += (self.noise.next() * 14.0 - self.drift[side]) * 0.0006;
                let [body, whistle, leaves, hiss] = &mut self.sides[side];
                let pitch = (190.0 + 430.0 * gust) * (1.0 + self.drift[side].clamp(-0.35, 0.35));
                let low = body.step(white, pitch, 0.9)[1];
                let thin = whistle.step(white, pitch * 2.7, 0.12)[1];
                let dry = leaves.step(white, 3400.0 + 900.0 * gust, 1.1)[1];
                *out += wind * 0.75 * (low * (0.25 + 1.1 * gust) + thin * 0.035 * gust + dry * 0.22 * gust * gust);
                let [_, band, high] = hiss.step(white, 2300.0, 1.4);
                *out += rain * (band * 0.3 + high * 0.06);
            }
            // drops near by, over the hiss of those further off
            if self.noise.next() > 1.0 - 2.0 * rain * 70.0 / RATE as f32 {
                let hz = 1500.0 + 2600.0 * self.noise.next().abs();
                let new = Drop { phase: 0.0, step: hz / RATE as f32 * std::f32::consts::TAU, gain: 0.02 + 0.07 * self.noise.next().powi(4), pan: self.noise.next() };
                if let Some(d) = self.drops.iter_mut().find(|d| d.gain < 0.0005) {
                    *d = new;
                }
            }
            for d in self.drops.iter_mut().filter(|d| d.gain >= 0.0005) {
                d.phase += d.step;
                d.gain *= 0.9955;
                let s = d.phase.sin() * d.gain;
                out[0] += s * (1.0 - d.pan) * 0.5;
                out[1] += s * (1.0 + d.pan) * 0.5;
            }
        }
        self.right = Some(out[1]);
        Some(out[0])
    }
}

macro_rules! endless_stereo {
    ($($t:ty),*) => {$(
        impl Source for $t {
            fn current_span_len(&self) -> Option<usize> { None }
            fn channels(&self) -> ChannelCount { STEREO }
            fn sample_rate(&self) -> SampleRate { HZ }
            fn total_duration(&self) -> Option<Duration> { None }
        }
    )*};
}
endless_stereo!(Score, Voice, Master, Weather);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn score_follows_the_clock_and_disconnects() {
        let mut sound = Sound::default();
        sound.record();
        let mut seq = Sequence::new(2.).with_score(&[0, 64, 0, 192, 0, 32, 0, 224]);
        sound.sync_score(Some(&mut seq), 1.);
        let first = sound.score.clone().unwrap();
        assert_eq!(first.target.load(Relaxed), 0);
        seq.seek(1. / RATE as f64);
        sound.sync_score(Some(&mut seq), 1.);
        assert_eq!(first.target.load(Relaxed), STOP);
        assert_eq!(sound.score.as_ref().unwrap().target.load(Relaxed), 1);
        seq.pause(true);
        sound.sync_score(Some(&mut seq), 1.);
        assert!(sound.score.is_none());
        seq.pause(false);
        sound.sync_score(Some(&mut seq), 1.);
        let resumed = sound.score.clone().unwrap();
        assert_eq!(resumed.target.load(Relaxed), 1);
        sound.sync_score(None, 1.);
        assert_eq!(resumed.target.load(Relaxed), STOP);
    }

    #[test]
    fn score_corrects_drift_between_stereo_pairs() {
        let clock = Arc::new(ScoreClock { target: AtomicU32::new(0), pace: Dial::default() });
        clock.pace.set(1.);
        let mut score = Score { pcm: &[0, 64, 0, 192], clock: clock.clone(), at: RATE as f64, last: RATE, right: false };
        assert_eq!(score.next(), Some(0.5));
        assert_eq!(score.next(), Some(-0.5));
        // No new picture. Advancing past the drift threshold must not replay the pulse.
        assert!(score.by_ref().take(RATE as usize).all(|v| v == 0.));
        assert_eq!(score.next(), Some(0.));
        clock.target.store(STOP, Relaxed);
        assert_eq!(score.next(), Some(0.));
        assert_eq!(score.next(), None);
    }

    #[test]
    fn recorded_score_plays_a_pulse_once_at_the_scripted_pace() {
        // A ten millisecond tone a quarter second into a one second score.
        static PCM: [u8; RATE as usize * 4] = {
            let mut pcm = [0; RATE as usize * 4];
            let mut i = RATE as usize / 4;
            while i < RATE as usize / 4 + RATE as usize / 100 {
                pcm[4 * i + 1] = 32;
                pcm[4 * i + 3] = 32;
                i += 1;
            }
            pcm
        };
        for pace in [0.5, 1., 2.] {
            let mut sound = Sound::default();
            sound.record();
            let mut seq = Sequence::new(1.).with_score(&PCM);
            for _ in 0..60 {
                sound.sync_score(Some(&mut seq), pace);
                seq.advance(pace as f64 / 60., |_| {});
                sound.tick(1. / 60.);
                sound.advance(1. / 60.);
            }
            let mix = sound.out.as_ref().unwrap().held.as_ref().unwrap();
            let starts: Vec<_> = mix.chunks_exact(2).enumerate().filter_map(|(i, pair)| {
                (pair[0] > 0.1 && (i == 0 || mix[2 * i - 2] <= 0.1)).then_some(i)
            }).collect();
            assert_eq!(starts.len(), 1, "pace {pace}: {starts:?}");
            assert!(starts[0].abs_diff((RATE as f32 / 4. / pace) as usize) <= 1);
        }
    }

    fn loudness(s: &[f32]) -> f32 {
        (s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32).sqrt()
    }

    /// Records `secs`, as a game drawing 60 frames a second would.
    fn run(sound: &mut Sound, secs: f32) -> Vec<f32> {
        let from = sound.out.as_ref().unwrap().held.as_ref().unwrap().len();
        for _ in 0..(secs * 60.0) as usize {
            sound.tick(1.0 / 60.0);
            sound.advance(1.0 / 60.0);
        }
        sound.out.as_ref().unwrap().held.as_ref().unwrap()[from..].to_vec()
    }

    #[test]
    fn silent_until_there_is_weather() {
        let mut s = Sound::default();
        s.record();
        assert_eq!(loudness(&run(&mut s, 0.5)), 0.0);
        s.dials.rain.set(1.0);
        run(&mut s, 1.0);
        assert!(loudness(&run(&mut s, 0.5)) > 0.01);
    }

    #[test]
    fn a_gust_is_louder_than_a_lull() {
        let mut s = Sound::default();
        s.record();
        s.dials.wind.set(0.5);
        s.dials.gust.set(0.1);
        run(&mut s, 2.0);
        let lull = loudness(&run(&mut s, 1.0));
        s.dials.gust.set(0.9);
        run(&mut s, 2.0);
        assert!(loudness(&run(&mut s, 1.0)) > lull * 1.8);
    }

    #[test]
    fn a_clip_plays_on_its_side_and_ends() {
        let mut s = Sound::default();
        s.record();
        run(&mut s, 0.5);
        let clip: Clip = (0..4410).map(|i| (i as f32 * 0.1).sin() * 0.5).collect();
        s.play(&clip, 1.0, -1.0, 1.0);
        let heard = run(&mut s, 0.5);
        let side = |n: usize| loudness(&heard.iter().skip(n).step_by(2).copied().collect::<Vec<_>>());
        assert!(side(0) > 0.1 && side(1) < 0.001, "{} {}", side(0), side(1));
        assert_eq!(Arc::strong_count(&s.voices), 1);
    }

    #[test]
    fn nothing_goes_over_full_loudness() {
        let mut s = Sound::default();
        s.record();
        run(&mut s, 0.5);
        let clip: Clip = vec![1.0; 4410].into();
        for _ in 0..40 {
            s.play(&clip, 1.0, 0.0, 1.0);
        }
        assert!(run(&mut s, 0.3).iter().all(|v| v.abs() <= 1.0));
    }

    #[test]
    fn fades_out_when_frames_stop_and_comes_back() {
        let mut s = Sound::default();
        s.record();
        s.dials.rain.set(1.0);
        run(&mut s, 2.0);
        s.advance(3.0);
        let held = s.out.as_ref().unwrap().held.as_ref().unwrap();
        assert!(loudness(&held[held.len() - 2000..]) < 0.0001);
        run(&mut s, 0.5);
        assert!(loudness(&run(&mut s, 0.5)) > 0.01);
    }

    /// Needs a computer with a sound device: `cargo test -- --ignored`. Plays silence.
    #[test]
    #[ignore]
    fn a_real_device_takes_what_is_mixed() {
        let mut s = Sound::default();
        s.mute(true);
        s.open();
        assert!(s.device.is_some());
        std::thread::sleep(Duration::from_millis(300));
        assert!(s.dials.since.load(Relaxed) > RATE / 20);
    }

    #[test]
    fn muted_is_silent() {
        let mut s = Sound::default();
        s.record();
        s.dials.rain.set(1.0);
        run(&mut s, 1.0);
        s.mute(true);
        run(&mut s, 0.5);
        assert!(loudness(&run(&mut s, 0.5)) < 0.0001);
    }
}
