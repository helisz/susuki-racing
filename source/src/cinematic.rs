//! Real-time direction of a running game. The game owns the sequence and resolves
//! actors against this frame's scene. Nothing here owns a level, renderer or save.
use crate::scene::{Object, Scene};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Completed,
    Skipped,
    Cancelled,
}

#[derive(Clone, Copy, Debug)]
pub struct Policy {
    /// Keep calling the game's update (or its stand-in player).
    pub gameplay: bool,
    /// Pass controls to gameplay during the sequence.
    pub input: bool,
    /// Step scene motion, particles, day and weather independently of gameplay.
    pub ambient: bool,
    /// Call Play::ui while the sequence is active.
    pub hud: bool,
    /// Honor skip requests. Cancellation is always available.
    pub skippable: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            gameplay: false,
            input: false,
            ambient: true,
            hud: false,
            skippable: true,
        }
    }
}

/// How a track approaches its next key.
#[derive(Clone, Copy, Debug)]
pub enum Ease {
    Hold,
    Linear,
    Smooth,
}
impl Ease {
    /// How far along, 0 to 1, a move is when `x` of its time (0 to 1) has passed.
    pub fn sample(self, x: f32) -> f32 {
        let x = x.clamp(0., 1.);
        match self {
            Self::Hold => f32::from(x >= 1.),
            Self::Linear => x,
            Self::Smooth => x * x * (3. - 2. * x),
        }
    }
}

/// The current gameplay view. Rotation is in radians, tilt in degrees and shake in art pixels.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    pub center: [f32; 2],
    pub angle: f32,
    pub tilt: f32,
    pub shake: [f32; 2],
}

pub trait Blend: Copy {
    fn blend(self, to: Self, amount: f32) -> Self;
}
impl Blend for f32 {
    fn blend(self, to: Self, k: f32) -> Self {
        self + (to - self) * k
    }
}
impl Blend for [f32; 2] {
    fn blend(self, to: Self, k: f32) -> Self {
        [self[0].blend(to[0], k), self[1].blend(to[1], k)]
    }
}
impl Blend for Lens {
    fn blend(self, to: Self, k: f32) -> Self {
        // Angles are unwrapped so an author can deliberately make a full turn.
        Self {
            center: self.center.blend(to.center, k),
            angle: self.angle.blend(to.angle, k),
            tilt: self.tilt.blend(to.tilt, k),
            shake: self.shake.blend(to.shake, k),
        }
    }
}

/// An initial value at zero and strictly increasing keys, measured in seconds.
/// Samples before the first or after the last key hold that endpoint.
pub struct Track<T>(Vec<(f32, T, Ease)>);
impl<T: Blend> Track<T> {
    pub fn new(initial: T) -> Self {
        Self(vec![(0., initial, Ease::Hold)])
    }
    pub fn at(mut self, seconds: f32, value: T, ease: Ease) -> Self {
        assert!(
            seconds.is_finite() && seconds > self.0.last().unwrap().0,
            "key times must increase"
        );
        self.0.push((seconds, value, ease));
        self
    }
    pub fn sample(&self, seconds: f32) -> T {
        let next = self.0.partition_point(|key| key.0 <= seconds);
        let (a, start, _) = self.0[next.saturating_sub(1)];
        match self.0.get(next) {
            Some(&(b, end, ease)) if next > 0 => {
                start.blend(end, ease.sample((seconds - a) / (b - a)))
            }
            _ => start,
        }
    }
}

/// An active sequence is exposed through Play::sequence. Remove it in
/// Play::finish_sequence. Seeking samples a pose without firing past cues.
pub struct Sequence {
    pub policy: Policy,
    duration: f64,
    time: f64,
    paused: bool,
    cues: Vec<(f64, &'static str)>,
    next: usize,
    end: Option<End>,
    finished: bool,
    score: Option<&'static [u8]>,
    resync: bool,
}

impl Sequence {
    pub fn new(seconds: f64) -> Self {
        assert!(seconds.is_finite() && seconds > 0.);
        Self {
            policy: Policy::default(),
            duration: seconds,
            time: 0.,
            paused: false,
            cues: vec![],
            next: 0,
            end: None,
            finished: false,
            score: None,
            resync: true,
        }
    }
    /// Optional stereo PCM16-LE at sound::RATE. The runner follows the clock and
    /// releases the score on all three exits. Enable Play::has_sound in a window.
    pub fn with_score(mut self, pcm: &'static [u8]) -> Self {
        assert!(
            pcm.len().is_multiple_of(4),
            "a stereo frame needs four bytes"
        );
        self.score = Some(pcm);
        self.resync = true;
        self
    }
    pub(crate) fn score(&mut self) -> Option<(&'static [u8], f64, bool)> {
        if self.finished || self.paused || self.end.is_some() {
            return None;
        }
        Some((self.score?, self.time, std::mem::take(&mut self.resync)))
    }
    /// Register a one-shot event. Equal-time events retain their declaration order.
    pub fn cue(mut self, at: f64, name: &'static str) -> Self {
        assert!((0.0..=self.duration).contains(&at));
        self.cues.push((at, name));
        self.cues.sort_by(|a, b| a.0.total_cmp(&b.0));
        self
    }
    pub fn time(&self) -> f32 {
        self.time as f32
    }
    pub fn active(&self) -> bool {
        !self.finished
    }
    pub fn paused(&self) -> bool {
        self.paused
    }
    pub fn pause(&mut self, paused: bool) {
        self.paused = paused;
    }
    /// Sample a time without firing cues. A rewind re-arms cues after the new position.
    pub fn seek(&mut self, t: f64) {
        assert!(t.is_finite());
        self.resync = true;
        self.time = t.clamp(0., self.duration);
        self.next = self.cues.partition_point(|c| c.0 <= self.time);
    }
    pub fn skip(&mut self) {
        if self.policy.skippable && self.end.is_none() {
            self.end = Some(End::Skipped);
        }
    }
    pub fn cancel(&mut self) {
        self.end = Some(End::Cancelled);
    }
    /// Dispatch all crossed markers, including simultaneous cues in authored order.
    /// Skipping never fast-forwards through story or sound callbacks.
    pub(crate) fn advance(&mut self, dt: f64, mut cue: impl FnMut(&'static str)) -> Option<End> {
        if self.finished {
            return None;
        }
        if self.end.is_none() && !self.paused {
            assert!(dt.is_finite() && dt >= 0.);
            self.time = (self.time + dt).min(self.duration);
            // Repeated fractions of a frame can end a few ulps short of a cue.
            let epsilon = 1e-9;
            if self.duration - self.time < epsilon {
                self.time = self.duration;
            }
            while let Some(&(at, name)) = self.cues.get(self.next) {
                if at > self.time + epsilon {
                    break;
                }
                self.next += 1;
                cue(name);
            }
            if self.time >= self.duration {
                self.end = Some(End::Completed);
            }
        }
        let end = self.end.take();
        self.finished = end.is_some();
        end
    }
}

/// A stack drawn only for this frame.
pub struct Actor {
    pub object: Object,
    /// Pin a zero-based body frame and sample its moving parts at that instant.
    pub frame: Option<usize>,
    pub shadow: bool,
    pub(crate) bound: bool,
}

/// Temporary drawing instructions. Gameplay positions, collisions and the spatial
/// index stay intact even when a character moves outside its original grid cell.
pub struct Shot {
    pub time: f32,
    pub camera: Lens,
    /// Suppress the original stacks, flat sprites and particles for this frame.
    pub hide_world: bool,
    // None hides the original. Some(i) also binds it to a temporary actor.
    overrides: std::collections::HashMap<usize, Option<usize>>,
    pub(crate) actors: Vec<Actor>,
}

impl Shot {
    pub fn new(time: f32, camera: Lens) -> Self {
        Self {
            time,
            camera,
            hide_world: false,
            overrides: Default::default(),
            actors: vec![],
        }
    }
    /// Hide an original stack. A replacement, if any, is still visible.
    pub fn hide(&mut self, index: usize) {
        self.overrides.entry(index).or_default();
    }
    pub fn is_hidden(&self, index: usize) -> bool {
        self.hide_world || self.overrides.contains_key(&index)
    }
    /// Add a temporary stack animated on the sequence clock.
    pub fn spawn(&mut self, object: Object) -> &mut Actor {
        self.actors.push(Actor {
            object,
            frame: None,
            shadow: true,
            bound: false,
        });
        self.actors.last_mut().unwrap()
    }
    /// Bind by this frame's scene index, keeping the scene clock and animation phase.
    /// Repeated edits compose on the same copy.
    pub fn actor(&mut self, scene: &Scene, index: usize) -> Option<&mut Actor> {
        let object = scene.objects.get(index)?;
        if let Some(&Some(i)) = self.overrides.get(&index) {
            return self.actors.get_mut(i);
        }
        self.overrides.insert(index, Some(self.actors.len()));
        let actor = self.spawn(object.clone());
        actor.bound = true;
        Some(actor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Extras;
    use crate::scene::{Camera, Options};

    fn walker(pos: [f32; 2]) -> (crate::assets::Assets, Scene, Camera, Shot) {
        let assets = crate::assets::load(std::path::Path::new("assets"), None).unwrap();
        let object = Object { def: assets.def("walker").unwrap(), pos, phase: 0.125, ..Object::default() };
        let mut scene = Scene::new(vec![object], [12000.; 2], None, Default::default());
        scene.regrid();
        let cam = Camera { center: [100.; 2], angle: 0., view: [200.; 2], squash: 0.5, shake: [0.; 2] };
        let shot = Shot::new(0., Lens { center: cam.center, angle: 0., tilt: 30., shake: cam.shake });
        (assets, scene, cam, shot)
    }

    #[test]
    fn binding_preserves_the_scene_pose_and_pinning_freezes_the_parts() {
        let (assets, mut scene, cam, mut shot) = walker([100.; 2]);
        let sample = |scene: &Scene, frame: Option<&Shot>| {
            let mut out = Vec::new();
            let opts = Options { spacing: 1., top_first: true };
            assert_eq!(scene.emit_directed(&assets, &cam, &opts, frame, &mut out, &mut Extras::default()), 1);
            assert!(!out.is_empty());
            bytemuck::cast_slice::<_, u8>(&out).to_vec()
        };
        scene.time = 0.375;
        shot.actor(&scene, 0).unwrap();
        assert!(sample(&scene, None) == sample(&scene, Some(&shot)));
        shot.actor(&scene, 0).unwrap().frame = Some(0);
        let pinned = sample(&scene, Some(&shot));
        scene.time += 0.375;
        shot.time += 0.375;
        assert!(pinned == sample(&scene, Some(&shot)));
        shot.actor(&scene, 0).unwrap().frame = None;
        assert!(sample(&scene, None) == sample(&scene, Some(&shot)));
        assert!(pinned != sample(&scene, None));

        // A new stack has no scene pose and runs on sequence time.
        let mut spawned = Shot::new(0., shot.camera);
        spawned.hide_world = true;
        spawned.spawn(scene.objects[0].clone());
        let first = sample(&scene, Some(&spawned));
        scene.time += 0.375;
        assert!(first == sample(&scene, Some(&spawned)));
        spawned.time += 0.375;
        assert!(first != sample(&scene, Some(&spawned)));
    }

    #[test]
    fn directed_stacks_are_culled_at_their_drawn_position() {
        let (assets, scene, cam, mut shot) = walker([10000.; 2]);
        let opts = Options { spacing: 1., top_first: true };
        let mut out = Vec::new();
        shot.actor(&scene, 0).unwrap();
        shot.spawn(scene.objects[0].clone());
        assert_eq!(scene.emit_directed(&assets, &cam, &opts, Some(&shot), &mut out, &mut Extras::default()), 0);
        assert!(out.is_empty());
        shot.actor(&scene, 0).unwrap().object.pos = cam.center;
        assert_eq!(scene.emit_directed(&assets, &cam, &opts, Some(&shot), &mut out, &mut Extras::default()), 1);
        assert!(!out.is_empty());
        assert_eq!(scene.emit(&assets, &cam, &opts, &mut out), 0);
    }

    #[test]
    fn crossed_markers_pause_seek_and_end_once() {
        let mut seq = Sequence::new(2.)
            .cue(1., "a")
            .cue(0., "start")
            .cue(1., "b")
            .cue(2., "end");
        let mut log = vec![];
        seq.advance(1.1, |m| log.push(m));
        assert_eq!(log, ["start", "a", "b"]);
        seq.pause(true);
        assert_eq!(seq.advance(2., |_| panic!()), None);
        seq.seek(0.5);
        seq.pause(false);
        assert_eq!(seq.advance(2., |m| log.push(m)), Some(End::Completed));
        assert_eq!(log, ["start", "a", "b", "a", "b", "end"]);
        assert_eq!(seq.advance(1., |_| panic!()), None);
    }
    #[test]
    fn skip_and_cancel_are_distinct() {
        let mut s = Sequence::new(1.).cue(0.1, "noise");
        s.skip();
        assert_eq!(s.advance(1., |_| panic!()), Some(End::Skipped));
        let mut s = Sequence::new(1.);
        s.policy.skippable = false;
        s.skip();
        assert_eq!(s.advance(0.1, |_| panic!()), None);
        s.cancel();
        assert_eq!(s.advance(1., |_| panic!()), Some(End::Cancelled));
    }
    #[test]
    fn cue_order_and_completion_are_independent_of_frame_rate() {
        for hz in [24, 30, 48, 60, 120] {
            let mut s = Sequence::new(49.)
                .cue(0., "start")
                .cue(10.5, "cut")
                .cue(49., "finish");
            let mut cues = vec![];
            for frame in 1..=49 * hz {
                let end = s.advance(1. / hz as f64, |c| cues.push(c));
                assert_eq!(end, (frame == 49 * hz).then_some(End::Completed));
            }
            assert_eq!(cues, ["start", "cut", "finish"]);
        }
    }
    #[test]
    fn tracks_support_holds_and_local_time() {
        let track = Track::new(0.)
            .at(2., 1., Ease::Smooth)
            .at(3., 4., Ease::Hold);
        assert_eq!(track.sample(-1.), 0.);
        assert_eq!(track.sample(1.), 0.5);
        assert_eq!(track.sample(2.9), 1.);
        assert_eq!(track.sample(3.), 4.);
    }
}
