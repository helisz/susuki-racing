//! The browser test page's program: one small scene for every engine feature that a still picture cannot prove, to be
//! looked at and poked in a real browser. Not a game. `web/lab.html` shows these scenes as tabs.
//!
//!   node tools/build-lab.js        then        node tools/serve-web.js        and open http://localhost:8080/lab.html
//!
//! It also runs outside a browser, for a first look without a window:
//!
//!   cargo run --release --example lab -- --bench --frames 30 --scene pointer --ui sharp --shot out/lab.png
//!
//! The scenes of `examples/stacks.rs` and `examples/hooks.rs` are shown as they are; `pointer`, `packs`, `combo`, `grove` and `cutscene`
//! are this program's own. It loads two packs, the shared one and Lamplighter's, so every scene also tests that.

use std::f32::consts::PI;
use std::path::Path;
use susuki::app::{self, Args, Ask, Keys, Play, Setup};
use susuki::assets::Assets;
use susuki::cinematic::{Blend, Ease, End, Lens, Sequence, Shot, Track};
use susuki::effects::Effects;
use susuki::level::Level;
use susuki::scene::{tilt_lift, Meadow, Motion, Object, Rng, Scene};
use susuki::ui::{self, Ui, UiInput};

#[allow(dead_code)]
#[path = "../hooks.rs"]
mod hooks;
#[allow(dead_code)]
#[path = "../stacks.rs"]
mod stacks;

const PACKS: [&str; 2] = ["assets", "examples/lamplighter/assets"];

const HELP: &str = "\
lab [options]

  --scene NAME      pointer (default): where the UI thinks the pointer and the world are. With --ui sharp or native
                    the UI is drawn at the window's resolution
                    packs: objects of the shared pack beside objects of a second pack
                    combo: a falling pine, a ghost and a tilted car on ground tiles, with soft shadow edges
                    grove, grove-plain: a dense field with or without shared scenery layers
                    cutscene: a cutscene over a running scene: the camera, an actor, cues and the handoff. PASS/FAIL
                    tiles: the ground tile demo level
                    hud, director: the scenes of examples/hooks.rs (city and director)
                    anything else: a scene of examples/stacks.rs (see-through, mixed, roll-ID, fall-ID, speed-ID ...)
";

fn on_grass(mut scene: Scene) -> Scene {
    scene.meadow = Some(Meadow { yard: [-4000.0, -4000.0], yard_r: 10.0, swing: 0.0, swing_len: 100.0, half: 4.0, stream: None });
    scene.day = Some(0.5);
    scene.wind.strength = 0.0;
    scene
}

fn find(assets: &Assets, id: &str) -> Result<usize, String> {
    assets.def(id).ok_or_else(|| format!("there is no object called {id}"))
}

/// Where the four lanterns of the pointer scene stand.
const POSTS: [[f32; 2]; 4] = [[140.0, 120.0], [340.0, 120.0], [140.0, 240.0], [340.0, 240.0]];

/// Shows what the UI is told: its size, where the picture is in it, where the pointer is and what is under it.
struct Pointer {
    /// UI px tall to aim for when the UI is drawn at the window's resolution; 0 is one UI px to the screen px.
    sharp: Option<f32>,
    clicks: [u32; 3],
    held: f32,
}

impl Play for Pointer {
    fn update(&mut self, _: &mut Scene, _: &Assets, _: &Keys, _: f32, _: f32) {}
    fn auto(&mut self, _: &mut Scene, _: &Assets, _: f32, _: f32) {}
    fn done(&self) -> bool {
        false
    }
    fn report(&self, _cut: bool) -> bool {
        true
    }
    fn focus(&self) -> [f32; 2] {
        [240.0, 180.0]
    }
    fn hud_scale(&self, window: [f32; 2], _picture_scale: f32) -> Option<f32> {
        self.sharp.map(|tall| if tall > 0.0 { (window[1] / tall).floor().max(1.0) } else { 1.0 })
    }

    fn ui(&mut self, ui: &mut Ui, input: &UiInput) -> Ask {
        let [w, h] = ui.size;
        // the UI's own corners: all four must touch the corners of what it covers
        for (x, y) in [(0.0, 0.0), (w - 9.0, 0.0), (0.0, h - 9.0), (w - 9.0, h - 9.0)] {
            ui.rect(x, y, 9.0, 9.0, ui::RED);
            ui.rect(x + 2.0, y + 2.0, 5.0, 5.0, ui::WHITE);
        }
        // the picture's edge as the UI is told it
        let [px, py, pw, ph] = ui.picture;
        ui.frame(px, py, pw, ph, ui::TEAL);
        // a ring round each lantern's foot and a dot on its top: they must stay on the lanterns
        for (n, post) in POSTS.iter().enumerate() {
            let foot = ui.over(*post, 0.0);
            let top = ui.over(*post, 38.0);
            ui.ring(foot[0], foot[1], 9.0 * ui.zoom.max(1.0), 1.0, ui::GOLD);
            ui.line(foot, top, 1.0, ui::GOLD);
            ui.label(top[0] - 3.0, top[1] - 10.0, 1.0, ui::GOLD, &format!("{}", n + 1));
        }
        // three buttons that light up under the pointer and count clicks
        let (bw, bh) = (58.0, 16.0);
        let y = h - bh - 14.0;
        for n in 0..3 {
            let x = (w * 0.5 - (bw * 3.0 + 12.0) * 0.5 + (bw + 6.0) * n as f32).floor();
            let inside = input.pointer.is_some_and(|p| p[0] >= x && p[0] < x + bw && p[1] >= y && p[1] < y + bh);
            if inside && input.click {
                self.clicks[n] += 1;
            }
            ui.rect(x, y, bw, bh, if inside { ui::GOLD } else { ui::INK });
            ui.frame(x, y, bw, bh, ui::WHITE);
            ui.text(x + 5.0, y + 4.0, 1.0, if inside { ui::INK } else { ui::WHITE }, &format!("{} : {}", ["A", "B", "C"][n], self.clicks[n]));
        }
        self.held = if input.held { self.held + input.dt } else { 0.0 };
        // what the UI is told, as text
        let mut line = 12.0;
        let mut say = |ui: &mut Ui, text: String| {
            ui.label(14.0, line, 1.0, ui::WHITE, &text);
            line += ui::LINE;
        };
        say(ui, format!("UI {} x {}   {} SCREEN PX TO THE UI PX", w, h, ui.px.max(1.0)));
        say(ui, format!("PICTURE AT {}, {}   {} x {}   ZOOM {}", px, py, pw, ph, ui.zoom));
        match input.pointer {
            Some(p) => say(ui, format!("POINTER {:.0}, {:.0}{}", p[0], p[1], if input.held { format!("   HELD {:.1} S", self.held) } else { String::new() })),
            None => say(ui, "POINTER: NOT OVER THE PAGE".to_string()),
        }
        // a cross exactly under the pointer
        if let Some([x, y]) = input.pointer {
            let c = if input.held { ui::RED } else { ui::WHITE };
            ui.rect(x.floor() - 6.0, y.floor(), 13.0, 1.0, c);
            ui.rect(x.floor(), y.floor() - 6.0, 1.0, 13.0, c);
            ui.ring(x.floor() + 0.5, y.floor() + 0.5, 9.0, 1.0, c);
        }
        Ask::Nothing
    }
}

fn pointer(args: &Args, assets: &Assets) -> Result<Setup, String> {
    let lantern = find(assets, "lantern@1.5")?;
    let objects = POSTS.iter().map(|&pos| Object { def: lantern, pos, ..Object::default() }).collect();
    let scene = on_grass(Scene::new(objects, [480.0, 360.0], None, Effects::new(&assets.sprites)));
    let sharp = match args.ui.as_deref() {
        Some("sharp") => Some(360.0),
        Some("native") => Some(0.0),
        _ => None,
    };
    Ok(Setup { play: Some(Box::new(Pointer { sharp, clicks: [0; 3], held: 0.0 })), ..Setup::new(scene) })
}

/// Names the objects of the packs scene and says which pack each came from.
struct Packs {
    shown: Vec<(usize, [f32; 2])>,
    middle: [f32; 2],
}

impl Play for Packs {
    fn update(&mut self, _: &mut Scene, _: &Assets, _: &Keys, _: f32, _: f32) {}
    fn auto(&mut self, _: &mut Scene, _: &Assets, _: f32, _: f32) {}
    fn done(&self) -> bool {
        false
    }
    fn report(&self, _cut: bool) -> bool {
        true
    }
    fn focus(&self) -> [f32; 2] {
        self.middle
    }
    fn ui(&mut self, ui: &mut Ui, _input: &UiInput) -> Ask {
        for (pack, pos) in &self.shown {
            let at = ui.over(*pos, 0.0);
            let text = format!("PACK {}", pack + 1);
            let x = at[0] - (ui::width(&text, 1.0) * 0.5).floor();
            ui.label(x, at[1] + 10.0, 1.0, if *pack == 0 { ui::WHITE } else { ui::GOLD }, &text);
        }
        ui.label(10.0, 10.0, 1.0, ui::WHITE, "TOP ROW: THE SHARED PACK.  BOTTOM ROW: LAMPLIGHTER'S OWN PACK");
        Ask::Nothing
    }
}

fn packs(assets: &Assets) -> Result<Setup, String> {
    let rows: [&[&str]; 2] = [&["lantern", "lantern@1.5", "pine@1.8", "shrine@2", "car"], &["lantern-out", "lantern-out@1.5", "lamplighter-idle", "lamplighter-run"]];
    let (mut objects, mut shown) = (Vec::new(), Vec::new());
    for (row, ids) in rows.iter().enumerate() {
        for (n, id) in ids.iter().enumerate() {
            let def = find(assets, id)?;
            let pos = [90.0 + n as f32 * 80.0, 110.0 + row as f32 * 110.0];
            objects.push(Object { def, pos, ..Object::default() });
            shown.push((assets.defs[def].pack, pos));
        }
    }
    let scene = on_grass(Scene::new(objects, [500.0, 340.0], None, Effects::new(&assets.sprites)));
    Ok(Setup { play: Some(Box::new(Packs { shown, middle: [250.0, 160.0] })), ..Setup::new(scene) })
}

/// The features together: things that fall, fade and lie tilted on painted ground, under soft-edged shadows.
struct Combo {
    first: usize,
    middle: [f32; 2],
}

impl Combo {
    fn step(&self, scene: &mut Scene, assets: &Assets) {
        let t = scene.time.rem_euclid(4.0);
        let down = (if t < 2.0 { t / 1.5 } else { (4.0 - t) / 1.5 }).clamp(0.0, 1.0);
        let pine = &mut scene.objects[self.first];
        pine.roll = 1e-4 + down * down * PI * 0.5;
        pine.alt = tilt_lift(&assets.defs[pine.def], pine.pitch, pine.roll, pine.tilt_at, pine.scale);
        scene.objects[self.first + 1].opacity = 0.5 + 0.5 * (scene.time * 1.5).cos();
        let car = &mut scene.objects[self.first + 2];
        car.turn = scene.time * 0.6;
        car.pitch = 0.5 * (scene.time * 2.0).sin();
        car.alt = tilt_lift(&assets.defs[car.def], car.pitch, car.roll, car.tilt_at, car.scale);
    }
}

impl Play for Combo {
    fn update(&mut self, scene: &mut Scene, assets: &Assets, _: &Keys, _: f32, _: f32) {
        self.step(scene, assets);
    }
    fn auto(&mut self, scene: &mut Scene, assets: &Assets, _: f32, _: f32) {
        self.step(scene, assets);
    }
    fn done(&self) -> bool {
        false
    }
    fn report(&self, _cut: bool) -> bool {
        true
    }
    fn focus(&self) -> [f32; 2] {
        self.middle
    }
}

fn combo(args: &Args, assets: &Assets) -> Result<Setup, String> {
    let mut scene = Level::load(Path::new("levels/tiles.json"))?.scene(assets)?;
    let [x, y] = scene.focus;
    let first = scene.objects.len();
    scene.objects.push(Object { def: find(assets, "pine@1.8")?, pos: [x - 70.0, y + 10.0], ..Object::default() });
    scene.objects.push(Object { def: find(assets, "shrine@2")?, pos: [x + 10.0, y + 30.0], opacity: 0.5, ..Object::default() });
    scene.objects.push(Object { def: find(assets, "car")?, pos: [x + 80.0, y], tint: [255, 190, 150], ..Object::default() });
    if args.shadow_edge.is_none() {
        scene.shadow_edge = 2.0;
    }
    Ok(Setup { play: Some(Box::new(Combo { first, middle: [x, y] })), ..Setup::new(scene) })
}

/// A cutscene over a scene that goes on being a game: the lamplighter walks to two lanterns and lights them while the
/// camera follows, a ghost of the shrine appears for a while and a pine is hidden. None of it moves anything in the
/// scene until the end, when the game takes over what was shown. In a window Space skips it, and it plays again.
struct Cutscene {
    seq: Option<Sequence>,
    camera: Track<Lens>,
    walk: Track<[f32; 2]>,
    /// The lamplighter, the two lanterns, the pine and the shrine: indices into the scene's objects.
    who: [usize; 5],
    lit: usize,
    run: usize,
    home: [f32; 2],
    cues: Vec<String>,
    ends: Vec<End>,
    /// The lamplighter was somewhere else in the scene than at home while the cutscene ran.
    moved: bool,
    /// Seconds since the cutscene ended.
    after: f32,
}

const LAMPS: [[f32; 2]; 2] = [[250.0, 150.0], [390.0, 230.0]];

impl Cutscene {
    fn start(&mut self, scene: &mut Scene, unlit: usize) {
        for n in 1..=2 {
            scene.objects[self.who[n]].def = unlit;
        }
        scene.objects[self.who[0]].pos = self.home;
        self.seq = Some(Sequence::new(8.0).cue(2.6, "light-1").cue(5.4, "light-2"));
        self.after = 0.0;
    }
}

impl Play for Cutscene {
    fn sequence(&mut self) -> Option<&mut Sequence> {
        self.seq.as_mut()
    }
    fn direct(&self, scene: &Scene, _assets: &Assets, shot: &mut Shot) {
        let t = shot.time;
        // the camera leaves the game's own and comes back to it
        shot.camera = shot.camera.blend(self.camera.sample(t), Ease::Smooth.sample(t.min(8.0 - t)));
        let at = self.walk.sample(t);
        let ahead = self.walk.sample(t + 0.05);
        if let Some(actor) = shot.actor(scene, self.who[0]) {
            let walking = ahead != at;
            actor.object.pos = at;
            if walking {
                actor.object.def = self.run;
                actor.object.turn = (ahead[0] - at[0]).atan2(at[1] - ahead[1]);
            }
        }
        shot.hide(self.who[3]);
        if (3.0..6.5).contains(&t) {
            let mut ghost = scene.objects[self.who[4]].clone();
            ghost.pos = [330.0, 130.0];
            ghost.opacity = 0.5 * Ease::Smooth.sample((t - 3.0).min(6.5 - t) * 2.0);
            ghost.tint = [150, 200, 255];
            shot.spawn(ghost).shadow = false;
        }
    }
    fn cue(&mut self, name: &str, scene: &mut Scene) {
        let n = if name == "light-1" { 1 } else { 2 };
        scene.objects[self.who[n]].def = self.lit;
        self.cues.push(name.to_string());
    }
    fn finish_sequence(&mut self, end: End, scene: &mut Scene, _assets: &Assets) {
        // skipped or played to the end, the game is left the same: both lanterns lit, the lamplighter beside the second
        if end != End::Cancelled {
            for n in 1..=2 {
                scene.objects[self.who[n]].def = self.lit;
            }
            scene.objects[self.who[0]].pos = self.walk.sample(8.0);
        }
        self.ends.push(end);
        self.seq = None;
    }
    fn update(&mut self, scene: &mut Scene, assets: &Assets, _: &Keys, _: f32, dt: f32) {
        self.after += dt;
        if self.seq.is_none() && self.after > 3.0 {
            if let Some(unlit) = assets.def("lantern-out") {
                self.start(scene, unlit);
            }
        }
    }
    fn auto(&mut self, _: &mut Scene, _: &Assets, _: f32, dt: f32) {
        self.after += dt;
    }
    fn ui(&mut self, ui: &mut Ui, _: &UiInput) -> Ask {
        ui.label(10.0, 10.0, 1.0, ui::WHITE, "THE GAME'S HUD: HIDDEN WHILE THE CUTSCENE PLAYS. IT PLAYS AGAIN IN A MOMENT");
        Ask::Nothing
    }
    fn frame(&mut self, frame: &mut app::Frame) {
        if self.seq.is_some() && frame.scene.objects[self.who[0]].pos != self.home {
            self.moved = true;
        }
    }
    fn done(&self) -> bool {
        self.seq.is_none() && self.after > 0.5
    }
    fn report(&self, cut: bool) -> bool {
        let checks = [
            ("the cues came once each, in order", self.cues == ["light-1", "light-2"]),
            ("the cutscene ended once, played through", self.ends == [End::Completed]),
            ("the lamplighter stayed where the game had it until the end", !self.moved),
        ];
        let mut ok = true;
        for (what, pass) in checks {
            if cut && !pass {
                println!("SKIP  {what} (the run was cut short)");
                continue;
            }
            println!("{}  {what}", if pass { "PASS" } else { "FAIL" });
            ok &= pass;
        }
        ok
    }
    fn focus(&self) -> [f32; 2] {
        [240.0, 190.0]
    }
    fn fixed_camera(&self) -> bool {
        true
    }
}

fn cutscene(assets: &Assets) -> Result<Setup, String> {
    let (unlit, lit) = (find(assets, "lantern-out")?, find(assets, "lantern")?);
    let home = [110.0, 210.0];
    let objects = vec![
        Object { def: find(assets, "lamplighter-idle")?, pos: home, motion: Motion::Free, ..Object::default() },
        Object { def: unlit, pos: LAMPS[0], ..Object::default() },
        Object { def: unlit, pos: LAMPS[1], ..Object::default() },
        Object { def: find(assets, "pine@1.8")?, pos: [300.0, 250.0], ..Object::default() },
        Object { def: find(assets, "shrine@2")?, pos: [120.0, 110.0], ..Object::default() },
    ];
    let mut scene = on_grass(Scene::new(objects, [480.0, 360.0], None, Effects::new(&assets.sprites)));
    scene.day = Some(0.82);
    let look = |center: [f32; 2], angle: f32, tilt: f32| Lens { center, angle, tilt, shake: [0.0; 2] };
    let beside = |p: [f32; 2]| [p[0] - 14.0, p[1] + 10.0];
    let mut play = Cutscene {
        seq: None,
        camera: Track::new(look(home, 0.0, 49.0))
            .at(2.4, look(LAMPS[0], 0.35, 40.0), Ease::Smooth)
            .at(3.2, look(LAMPS[0], 0.35, 40.0), Ease::Hold)
            .at(5.2, look(LAMPS[1], -0.3, 34.0), Ease::Smooth)
            .at(8.0, look([240.0, 190.0], 0.0, 49.0), Ease::Smooth),
        walk: Track::new(home)
            .at(2.4, beside(LAMPS[0]), Ease::Linear)
            .at(3.2, beside(LAMPS[0]), Ease::Hold)
            .at(5.2, beside(LAMPS[1]), Ease::Linear),
        who: [0, 1, 2, 3, 4],
        lit,
        run: find(assets, "lamplighter-run")?,
        home,
        cues: Vec::new(),
        ends: Vec::new(),
        moved: false,
        after: 0.0,
    };
    play.start(&mut scene, unlit);
    Ok(Setup { play: Some(Box::new(play)), ..Setup::new(scene) })
}

/// Same seeded field in both modes. Keep the walker last so it draws over the
/// grass on depth ties, and leave the middle open to see it bend the grass.
fn grove(assets: &Assets, shared: bool) -> Result<Setup, String> {
    let grass = [find(assets, "grass")?, find(assets, "grass@1.3")?, find(assets, "pampas")?];
    let trees = [find(assets, "pine@2.2")?, find(assets, "maple@2.2")?];
    let world = [1600.0, 1600.0];
    let centre = [800.0, 800.0];
    let mut objects = Vec::new();
    let mut rng = Rng(42);
    for i in 0..21_199 {
        let tree = i >= 20_000;
        let def = if tree { trees[rng.below(trees.len())] } else { grass[rng.below(grass.len())] };
        let mut pos = [rng.f() * world[0], rng.f() * world[1]];
        while tree && (pos[0] - centre[0]).hypot(pos[1] - centre[1]) < 210.0 {
            pos = [rng.f() * world[0], rng.f() * world[1]];
        }
        let paint = rng.below(assets.defs[def].paints.len());
        objects.push(Object { def, paint, pos, turn: rng.f() * 2.0 * PI, ..Object::default() });
    }
    let walker = objects.len();
    let motion = Motion::Circle { centre, radius: 55.0, speed: 0.12 };
    objects.push(Object { def: find(assets, "walker")?, pos: centre, motion, ..Object::default() });
    let mut scene = on_grass(Scene::new(objects, world, None, Effects::new(&assets.sprites)));
    scene.share_scenery = shared;
    scene.pusher_object = Some(walker);
    scene.wind.strength = 0.55;
    Ok(Setup::new(scene))
}

fn make(args: &Args, assets: &Assets) -> Result<Setup, String> {
    match args.scene.as_deref().unwrap_or("pointer") {
        "pointer" => pointer(args, assets),
        "packs" => packs(assets),
        "combo" => combo(args, assets),
        "cutscene" => cutscene(assets),
        "grove" => grove(assets, true),
        "grove-plain" => grove(assets, false),
        "tiles" => Ok(Setup::new(Level::load(Path::new("levels/tiles.json"))?.scene(assets)?)),
        "hud" => hooks::build("city", args, assets),
        "director" => hooks::build("director", args, assets),
        other => stacks::build(other, assets),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    app::main_with(&PACKS, "Lab", &format!("{HELP}{}", app::OPTIONS), &|_| false, &make);
}

/// In a browser: tools/build-lab.js writes the pack before it builds this.
#[cfg(target_arch = "wasm32")]
fn main() {
    app::web_with(&PACKS, "Lab", include_bytes!("../../target/lab.pack"), &make);
}
