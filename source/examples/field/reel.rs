//! The shots of the field's trailer. Each is a scene of its own, `--scene reel-NAME`, with its own cast, time of day,
//! weather and camera, and the player's moves written out:
//!
//!   field --bench --scene reel-gale --size 482x272 --video out/reel/gale.mkv --shot-scale 4 --wav out/reel/gale.wav
//!
//! `tools/make-reel.js` films them all and cuts them to the music. This is a part of `game.rs`, whose insides it needs.

use super::*;

pub const SHOTS: [&str; 12] = ["open", "gate", "guard", "whirl", "gale", "night", "rain", "fog", "yard", "gold", "lamps", "last"];

/// Somewhere out of sight, for bandits who are not in a shot.
const AWAY: V = [220.0, 300.0];

pub struct Reel {
    shot: String,
    /// Frames so far, and frames the shot has.
    t: usize,
    long: usize,
    camera: V,
    angle: f32,
    pace: f32,
    /// What happened when, for the cut.
    marks: Vec<(usize, String)>,
    /// Frame of the last shot's killing blow.
    fell: Option<usize>,
}

/// 0 to 1 between two frames, easing in and out.
fn ease(t: usize, from: usize, to: usize) -> f32 {
    let x = ((t as f32 - from as f32) / (to as f32 - from as f32)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The bandits near by walk up to `to` and stop `near` px from it.
fn march(game: &mut Game, to: V, near: f32, speed: f32, dt: f32) {
    for a in game.actors.iter_mut().filter(|a| a.team != 0 && matches!(a.state, State::Idle | State::Run) && len(sub(a.pos, to)) < 150.0) {
        a.facing = unit(sub(to, a.pos), a.facing);
        if len(sub(a.pos, to)) > near {
            // the fight takes whoever has no will of their own for standing still: it is told otherwise every frame
            let since = if a.state == State::Run { a.state_time } else { a.state_time + dt };
            (a.state, a.state_time) = (State::Run, since);
            a.pos = add(a.pos, mul(a.facing, speed * dt));
        }
    }
}

fn mix(a: V, b: V, k: f32) -> V {
    add(a, mul(sub(b, a), k))
}

impl Reel {
    /// Sets the stage for a shot.
    pub fn new(shot: &str, game: &mut Game, scene: &mut Scene) -> Result<Reel, String> {
        if !SHOTS.contains(&shot) {
            return Err(format!("there is no shot {shot}: there are {}", SHOTS.join(", ")));
        }
        let me = game.player;
        let (mut at, mut facing, mut foes): (V, V, Vec<(V, bool)>) = ([1070.0, 1770.0], [0.0, -1.0], Vec::new());
        let (mut day, mut rain, mut fog, mut long) = (0.735, 0.0, 0.0, 300);
        match shot {
            "open" => {}
            "gate" => {
                at = [1228.0, 1235.0];
                foes = vec![([1160.0, 985.0], false), ([1240.0, 985.0], false), ([1200.0, 830.0], false), ([1130.0, 850.0], false), ([1272.0, 850.0], false)];
            }
            "guard" => {
                (at, facing) = ([1185.0, 800.0], [1.0, 0.0]);
                foes = vec![([1250.0, 800.0], true)];
                day = 0.74;
            }
            "whirl" => {
                at = [640.0, 520.0];
                // a ring of six that closes in
                foes = (0..6).map(|i| (add(at, mul(turned([1.0, 0.0], i as f32 * PI / 3.0 + 0.3), 74.0)), false)).collect();
                day = 0.71;
            }
            "gale" => {
                (at, facing) = ([836.0, 1735.0], [1.0, 0.0]);
                foes = vec![([890.0, 1735.0], false), ([922.0, 1746.0], false), ([954.0, 1727.0], false), ([986.0, 1740.0], false), ([1016.0, 1732.0], false)];
                day = 0.75;
            }
            "night" => {
                at = [1200.0, 900.0];
                day = 0.96;
            }
            "rain" => {
                (at, facing) = ([960.0, 1340.0], [1.0, 0.0]);
                foes = vec![([1030.0, 1340.0], true), ([900.0, 1310.0], true), ([1000.0, 1390.0], true)];
                (day, rain) = (0.80, 1.0);
            }
            "fog" => {
                (at, facing) = ([640.0, 540.0], [0.0, -1.0]);
                foes = [[-84.0, -44.0], [-44.0, -82.0], [2.0, -96.0], [48.0, -80.0], [88.0, -40.0]].map(|d| (add(at, d), false)).to_vec();
                (day, fog) = (0.27, 0.5);
            }
            "yard" | "gold" | "lamps" => {
                (at, day) = match shot {
                    "yard" => ([1200.0, 800.0], 0.75),
                    "gold" => ([640.0, 520.0], 0.71),
                    _ => ([1200.0, 1095.0], 0.97),
                };
                let round = [[-52.0, -34.0], [52.0, -34.0], [-74.0, 14.0], [76.0, 10.0], [-40.0, 54.0], [44.0, 50.0], [0.0, -60.0]];
                foes = round.map(|d| (add(at, d), true)).to_vec();
                long = 900;
            }
            _ => {
                (at, facing) = ([1160.0, 800.0], [1.0, 0.0]);
                foes = vec![([1232.0, 800.0], false)];
                (day, long) = (0.755, 420);
            }
        }
        (scene.day, scene.day_secs) = (Some(day), 0.0);
        (scene.weather.rain, scene.weather.fog) = (rain, fog);
        game.spirit = SPIRIT;
        let radius = game.actors[me].kind.radius;
        game.actors[me].pos = game.world.push_out(at, radius, [0.0, 24.0]);
        game.actors[me].facing = facing;
        let mut foes = foes.into_iter();
        for i in (0..game.actors.len()).filter(|&i| i != me) {
            let (pos, awake) = foes.next().unwrap_or((add(AWAY, [i as f32 * 30.0, 0.0]), false));
            let pos = game.world.push_out(pos, radius, [0.0, 24.0]);
            let a = &mut game.actors[i];
            a.pos = pos;
            a.facing = unit(sub(at, pos), [0.0, 1.0]);
            if !awake {
                a.brain = None;
            }
        }
        // how much each of them can take, so that they fall when the shot wants it
        let frail = match shot {
            "last" => 10.0,
            "gale" => 18.0,
            "whirl" => 28.0,
            "guard" => 20.0,
            "yard" | "gold" | "lamps" => 40.0,
            _ => 60.0,
        };
        for a in game.actors.iter_mut().filter(|a| a.team != 0) {
            a.health = frail;
        }
        game.sync(scene);
        Ok(Reel { shot: shot.to_string(), t: 0, long, camera: at, angle: 0.0, pace: 1.0, marks: Vec::new(), fell: None })
    }

    pub fn done(&self) -> bool {
        self.t >= self.long
    }

    pub fn camera(&self) -> (V, f32) {
        (self.camera, self.angle)
    }

    pub fn pace(&self) -> f32 {
        self.pace
    }

    pub fn frame(&mut self, game: &mut Game, scene: &mut Scene, dt: f32) {
        let t = self.t;
        let me = game.player;
        let pos = game.actors[me].pos;
        // straight to a place, at a run
        let go = |to: V| if len(sub(to, pos)) > 5.0 { unit(sub(to, pos), [0.0, 0.0]) } else { [0.0, 0.0] };
        let mut input = Input::default();
        let seen = game.ticks;
        let swinging = game.actors.iter().filter(|a| a.team != 0 && a.alive() && a.state == State::Slash && !a.struck && len(sub(a.pos, pos)) < 50.0);
        let cut_in = swinging.map(|a| a.kind.hold + a.kind.windup - a.state_time).fold(9.0, f32::min);
        match self.shot.as_str() {
            "open" => {
                input.mv = go(if pos[1] > 1640.0 { [1074.0, 1630.0] } else { [1130.0, 1480.0] });
                self.camera = mix([880.0, 1765.0], [1075.0, 1600.0], ease(t, 0, 250));
            }
            "gate" => {
                input.mv = go(if pos[1] > 1170.0 { [1218.0, 1165.0] } else { [1200.0, 1075.0] });
                self.camera = mix([1215.0, 1190.0], [1200.0, 985.0], ease(t, 0, 260));
            }
            "guard" => {
                // the guard goes up just before the cut; then two cuts of its own while the bandit is stunned
                input.skills[Skill::Guard as usize] = cut_in < 0.1;
                if let Some(foe) = game.actors.iter().find(|a| a.team != 0 && a.stun > 0.0 && a.state == State::Hurt) {
                    let to = sub(foe.pos, pos);
                    input.mv = if len(to) > 22.0 { unit(to, [1.0, 0.0]) } else { mul(unit(to, [1.0, 0.0]), 0.05) };
                    input.slash = foe.state_time > 0.12 && len(to) < 30.0 && t % 4 == 0;
                }
                self.camera = mix([1200.0, 770.0], [1212.0, 780.0], ease(t, 0, 200));
            }
            "whirl" => {
                march(game, pos, 27.0, 46.0, dt);
                input.skills[Skill::Whirl as usize] = t == 70;
                self.camera = mix([640.0, 506.0], [640.0, 500.0], ease(t, 0, 200));
            }
            "gale" => {
                input.skills[Skill::Gale as usize] = t == 60;
                self.camera = mix([915.0, 1712.0], [975.0, 1712.0], ease(t, 60, 150));
            }
            "night" => {
                input.mv = mul(go([1200.0, 790.0]), 0.55);
                self.angle = -0.75 + 1.5 * ease(t, 0, 200);
                self.camera = [1200.0, 775.0];
            }
            "rain" => {
                game.spirit = 0.5;
                self.brawl(game, &mut input, cut_in, 0);
                self.camera = mix(self.camera, add(game.actors[me].pos, [0.0, -10.0]), if t == 0 { 1.0 } else { 0.06 });
            }
            "fog" => {
                // they come out of the fog toward the player, who waits
                march(game, pos, 36.0, 30.0, dt);
                self.camera = mix([640.0, 490.0], [640.0, 500.0], ease(t, 0, 200));
            }
            "yard" | "gold" | "lamps" => {
                game.spirit = SPIRIT;
                self.brawl(game, &mut input, cut_in, 1);
                let a = &mut game.actors[me];
                a.health = a.kind.health;
                self.camera = mix(self.camera, add(game.actors[me].pos, [0.0, -24.0]), if t == 0 { 1.0 } else { 0.07 });
            }
            _ => {
                // a dash in, one cut, and time slows down
                if t == 66 {
                    input.mv = [1.0, 0.0];
                }
                let foe = game.actors.iter().find(|a| a.team != 0 && len(sub(a.pos, pos)) < 120.0).map(|a| (a.pos, a.alive()));
                if let Some((at, true)) = foe {
                    if t >= 66 {
                        input.mv = if len(sub(at, pos)) > 24.0 { go(at) } else { [0.05, 0.0] };
                        input.slash = len(sub(at, pos)) < 27.0;
                    }
                }
                self.pace = match self.fell {
                    Some(at) => 0.22 + 0.78 * ease(t, at + 70, at + 130),
                    None => 1.0,
                };
                self.camera = mix([1200.0, 768.0], [1208.0, 780.0], ease(t, 0, 160));
            }
        }
        game.update(scene, &input, self.angle, dt);
        self.t += 1;
        for e in game.events.iter().filter(|e| e.tick > seen) {
            if let What::Hit { died: true, by, .. } = e.what {
                if by == me {
                    self.fell.get_or_insert(self.t);
                }
            }
            if !matches!(e.what, What::Swing { .. } | What::Clang { .. }) {
                self.marks.push((self.t, format!("{:?}", e.what)));
            }
        }
    }

    /// Fights whoever is there, boldly: whirls and gales as often as there is spirit for them.
    fn brawl(&self, game: &Game, input: &mut Input, cut_in: f32, skills: usize) {
        let me = game.player;
        let pos = game.actors[me].pos;
        let mut foes: Vec<V> = game.actors.iter().filter(|a| a.team != 0 && a.alive() && len(sub(a.pos, pos)) < 260.0).map(|a| a.pos).collect();
        foes.sort_by(|a, b| len(sub(*a, pos)).total_cmp(&len(sub(*b, pos))));
        let Some(&at) = foes.first() else { return };
        let (d, crowd) = (sub(at, pos), foes.iter().filter(|f| len(sub(**f, pos)) < 34.0).count());
        let far = len(d);
        // no two big moves right after each other
        let rested = self.t % 75 > 45;
        if cut_in < 0.1 {
            input.skills[Skill::Guard as usize] = true;
        } else if skills > 0 && rested && crowd >= 2 {
            input.skills[Skill::Whirl as usize] = true;
        } else if skills > 0 && rested && far > 55.0 {
            input.mv = unit(d, [1.0, 0.0]);
            input.skills[Skill::Gale as usize] = true;
        } else if far > 70.0 {
            input.mv = unit(d, [1.0, 0.0]);
            input.dash = self.t % 30 == 0;
        } else {
            input.mv = if far > 22.0 { unit(d, [1.0, 0.0]) } else { mul(unit(d, [1.0, 0.0]), 0.05) };
            input.slash = far < 30.0 && self.t % 4 == 0;
        }
    }

    pub fn report(&self) {
        for (frame, what) in &self.marks {
            println!("frame {frame}: {what}");
        }
    }
}
