//! Not a game: a small program that shows, and checks, what a game can do to the screen beyond the usual.
//! A stand-in "driver" goes round the engine's test city, with a HUD of round and slanted shapes over it.
//!
//!   cargo run --release --example hooks -- --bench --size 480x270 --frames 240 --shot out/hooks.png --shot-scale 2
//!   cargo run --release --example hooks -- --bench --scene director --frames 240 --shot out/director.png --shot-scale 3
//!
//! `--bench` opens no window, and ends with PASS or FAIL lines.
//!
//! `--scene director` is a game that does everything itself and still runs on `app::main`:
//! - its own camera, every frame: `Play::camera` circles the driver and `Play::tilt` nods;
//! - its own light shader and picture size: `Setup::lighting` (hooks.wgsl, below) and `Setup::size`;
//! - things that are in no scene: `Play::frame` adds a gunship's slices over the driver and tells the shader where
//!   the driver is;
//! - its own drawing with its own pipelines: `Play::pass` lays the road ahead on the ground before the light pass,
//!   and a marker into the finished picture after it.

use std::f32::consts::TAU;
use susuki::app::{self, Args, Frame, Keys, Play, Setup};
use susuki::assets::Assets;
use susuki::render::{self, Instance, Stage, Views};
use susuki::scene::Scene;
use susuki::ui::{self, Ui, UiInput, TURN};

const HELP: &str = "\
hooks [options]

  (no mode)         open a window: WASD or the arrows steer the driver
  --scene NAME      city (default): the engine's camera follows the driver. director: the program's own camera,
                    light shader, picture size, extra objects and drawing
  --ui sharp        draw the HUD at the window's resolution, about 360 UI px tall, instead of into the picture
  --ui native       the same, one UI px to the screen px
";

/// The driver's loop round the middle of the city takes this many seconds.
const LAP: f32 = 24.0;

/// The director's picture, whatever the window's size.
const PICTURE: (u32, u32) = (400, 225);

/// The director's light shader: the two functions `shaders/default.wgsl` has, with everything in
/// `shaders/light.wgsl` to call. The ground gets a ring that widens round the place `Play::frame` puts in
/// `Globals::ground2`, and the picture is tinted and darkened in two steps toward its edges.
const LIGHTING: &str = "
fn floor_colour(p: vec2<f32>) -> vec3<f32> {
  let far = distance(world_at(p), g.ground2.zw);
  let ring = 36.0 + 60.0 * fract(g.wind.w * 0.5);
  if (abs(far - ring) < 1.5 || far < 5.0) { return vec3<f32>(236.0, 190.0, 96.0); }
  return ground_at(p);
}
fn shade(p: vec2<f32>, colour: vec3<f32>, info: vec2<u32>) -> vec3<f32> {
  let edge = abs(p / g.view.xy - vec2<f32>(0.5)) * 2.0;
  let out = max(edge.x, edge.y);
  var c = colour * vec3<f32>(0.86, 1.0, 1.08);
  if (out > 0.86) { c *= 0.78; }
  if (out > 0.94) { c *= 0.78; }
  return c;
}
";

/// The director's own drawing: flat-coloured triangles, given in the picture's clip space. `fs_scene` writes what
/// the engine's slices write (a colour, and in the info picture a height of 1 and the bit that says `object`), so
/// the light pass lights and outlines it; `fs_picture` goes straight into the finished picture.
const OWN: &str = "
struct Corner { @builtin(position) pos: vec4<f32>, @location(0) colour: vec4<f32> }
@vertex fn vs(@location(0) at: vec2<f32>, @location(1) colour: vec4<f32>) -> Corner {
  var out: Corner;
  out.pos = vec4<f32>(at, 0.0, 1.0);
  out.colour = colour;
  return out;
}
struct Targets { @location(0) colour: vec4<f32>, @location(1) info: vec4<u32> }
@fragment fn fs_scene(in: Corner) -> Targets {
  var out: Targets;
  out.colour = in.colour;
  out.info = vec4<u32>(1u, 16u, 0u, 0u);
  return out;
}
@fragment fn fs_picture(in: Corner) -> @location(0) vec4<f32> { return in.colour; }
";

/// A corner of one of the director's triangles: where in clip space, and its colour.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Corner {
    at: [f32; 2],
    colour: [f32; 4],
}

/// What the director draws with, made at the first frame.
struct Own {
    scene: wgpu::RenderPipeline,
    picture: wgpu::RenderPipeline,
    corners: wgpu::Buffer,
}

const MAX_CORNERS: usize = 512;

impl Own {
    fn new(device: &wgpu::Device) -> Own {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("hooks"), source: wgpu::ShaderSource::Wgsl(OWN.into()) });
        let plain = |format| Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL });
        let pipeline = |entry: &str, targets: &[Option<wgpu::ColorTargetState>], depth: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("hooks"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Corner>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x4],
                    })],
                },
                primitive: Default::default(),
                // like the engine's own: nearer is greater, and the bare ground is 0. The road lies at 0 and does
                // not write, so it shows only where nothing stands
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: render::DEPTH,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry), compilation_options: Default::default(), targets }),
                multiview_mask: None,
                cache: None,
            })
        };
        Own {
            scene: pipeline("fs_scene", &[plain(render::COLOUR), plain(render::INFO)], true),
            picture: pipeline("fs_picture", &[plain(render::COLOUR)], false),
            corners: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("hooks"),
                size: (MAX_CORNERS * 2 * std::mem::size_of::<Corner>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
        }
    }
}

/// The camera a frame was drawn with, as `Play::frame` saw it.
#[derive(Clone, Copy, Default)]
struct Seen {
    center: [f32; 2],
    angle: f32,
    squash: f32,
    view: [f32; 2],
    shake: [f32; 2],
}

impl Seen {
    /// Where in the picture's clip space a place on the ground is, `up` px above it.
    fn clip(&self, at: [f32; 2], up: f32) -> [f32; 2] {
        let (s, c) = self.angle.sin_cos();
        let d = [at[0] - self.center[0], at[1] - self.center[1]];
        let px = [d[0] * c - d[1] * s + self.view[0] * 0.5 + self.shake[0], (d[0] * s + d[1] * c) * self.squash - up + self.view[1] * 0.5 + self.shake[1]];
        [px[0] / self.view[0] * 2.0 - 1.0, 1.0 - px[1] / self.view[1] * 2.0]
    }
}

/// What only the director's scene has.
struct Director {
    /// A gunship that is in no scene the engine knows of: a scene of its own, emitted into the frame.
    escort: Scene,
    slices: Vec<Instance>,
    own: Option<Own>,
    seen: Seen,
    /// For the checks: frames `Play::frame` saw, slices it added in the last, how far the camera it saw was from
    /// the one asked for (px, radians, squash) at worst, calls of `pass` at each stage, and whether the picture
    /// may have another size than the one asked for (--size was given).
    frames: usize,
    added: usize,
    off: [f32; 3],
    passes: [usize; 2],
    sized: bool,
}

struct Hooks {
    /// Where the driver is and which way it goes, in the world.
    pos: [f32; 2],
    dir: [f32; 2],
    /// Px a second, and the fastest it goes.
    speed: f32,
    clock: f32,
    world: [f32; 2],
    /// Every moving thing near the driver, for the minimap: its place relative to the driver.
    near: Vec<[f32; 2]>,
    /// What the checks at the end look at: quads in the last UI, and the most a frame had.
    quads: (usize, usize),
    /// `--ui sharp` or `--ui native`: the HUD is drawn at the window's resolution, about this many UI px tall
    /// (0: one UI px is one screen px).
    sharp: Option<f32>,
    /// The size and grain of the last UI.
    last_ui: ([f32; 2], f32),
    /// `--scene director`.
    director: Option<Director>,
}

const TOP: f32 = 240.0;
/// How far the minimap sees, in world px, and its radius on screen.
const SIGHT: f32 = 380.0;
const MAP: f32 = 30.0;

impl Hooks {
    fn new(args: &Args, scene: &Scene) -> Result<Hooks, String> {
        let sharp = match args.ui.as_deref() {
            None => None,
            Some("sharp") => Some(360.0),
            Some("native") => Some(0.0),
            Some(other) => return Err(format!("unknown --ui {other}: there are sharp and native")),
        };
        Ok(Hooks { pos: scene.focus, dir: [1.0, 0.0], speed: 0.0, clock: 0.0, world: scene.world, near: Vec::new(), quads: (0, 0), sharp, last_ui: ([0.0; 2], 0.0), director: None })
    }

    /// The director's camera: round the driver once in 20 seconds, nodding between 34 and 58 degrees.
    fn directed(&self) -> ([f32; 2], f32, f32) {
        (self.pos, self.clock * TAU / 20.0, 46.0 + 12.0 * (self.clock * 0.8).sin())
    }

    /// Where the stand-in driver is at a time: a loop round the middle, faster on the long sides.
    fn path(&self, t: f32) -> [f32; 2] {
        let a = t / LAP * TAU;
        [self.world[0] * 0.5 + a.cos() * self.world[0] * 0.22, self.world[1] * 0.5 + (2.0 * a).sin() * self.world[1] * 0.12]
    }

    fn step(&mut self, scene: &Scene, to: [f32; 2], dt: f32) {
        let d = [to[0] - self.pos[0], to[1] - self.pos[1]];
        let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
        if len > 1e-3 && dt > 0.0 {
            (self.dir, self.speed) = ([d[0] / len, d[1] / len], len / dt);
        } else {
            self.speed = 0.0;
        }
        self.pos = to;
        self.clock += dt;
        self.near.clear();
        for o in &scene.objects {
            let d = [o.pos[0] - self.pos[0], o.pos[1] - self.pos[1]];
            if matches!(o.motion, susuki::scene::Motion::Travel { .. }) && d[0] * d[0] + d[1] * d[1] < SIGHT * SIGHT {
                self.near.push(d);
            }
        }
    }

    /// A speed dial, a round minimap and slanted bars: everything `Ui` has for round and slanted things.
    fn hud(&self, ui: &mut Ui) {
        let [w, h] = ui.size;
        let part = (self.speed / TOP).clamp(0.0, 1.0);

        // the dial, bottom right: three quarters of a ring, from bottom left over the top to bottom right
        let (cx, cy, r) = (w - 44.0, h - 44.0, 34.0);
        let (from, sweep) = (TURN * 0.625, TURN * 0.75);
        ui.disc(cx, cy, r + 3.0, [12, 12, 18, 200]);
        ui.ring(cx, cy, r + 3.0, 1.0, [96, 92, 84, 255]);
        ui.arc(cx, cy, r, 5.0, from, from + sweep, [58, 56, 62, 255]);
        ui.arc(cx, cy, r, 5.0, from + sweep * 0.8, from + sweep, [112, 44, 40, 255]);
        ui.arc(cx, cy, r, 5.0, from, from + sweep * part, if part > 0.8 { ui::RED } else { ui::GOLD });
        for n in 0..=6 {
            let (s, c) = (from + sweep * n as f32 / 6.0).sin_cos();
            ui.line([cx + s * (r - 9.0), cy - c * (r - 9.0)], [cx + s * (r - 6.0), cy - c * (r - 6.0)], 1.0, ui::DIM);
        }
        let (s, c) = (from + sweep * part).sin_cos();
        ui.line([cx - s * 5.0, cy + c * 5.0], [cx + s * (r - 8.0), cy - c * (r - 8.0)], 2.0, ui::WHITE);
        ui.disc(cx, cy, 3.0, ui::WHITE);
        let number = format!("{:.0}", self.speed);
        ui.label((cx - ui::width(&number, 1.0) * 0.5).round(), cy + 14.0, 1.0, ui::WHITE, &number);

        // the minimap, top right: north is up, the driver in the middle, a dot for every moving thing near
        let (mx, my) = (w - 42.0, 50.0);
        ui.disc(mx, my, MAP + 2.0, ui::INK);
        ui.disc(mx, my, MAP, [34, 52, 60, 255]);
        ui.ring(mx, my, MAP * 0.5, 1.0, [52, 76, 84, 255]);
        for d in &self.near {
            let at = [d[0] / SIGHT * (MAP - 2.0), d[1] / SIGHT * (MAP - 2.0)];
            ui.rect(mx + at[0] - 1.0, my + at[1] - 1.0, 2.0, 2.0, ui::TEAL);
        }
        ui.line([mx, my], [mx + self.dir[0] * 9.0, my + self.dir[1] * 9.0], 1.0, ui::GOLD);
        ui.disc(mx, my, 2.0, ui::WHITE);
        ui.ring(mx, my, MAP + 2.0, 2.0, [150, 142, 128, 255]);
        ui.label(mx - 2.0, my - MAP - 13.0, 1.0, ui::WHITE, "N");

        // slanted bars, top left: one that empties and fills, one that leans the other way, and a cooldown
        let wave = 0.5 + 0.5 * (self.clock * 0.9).sin();
        ui.panel(4.0, 4.0, 142.0, 52.0);
        ui.label(10.0, 8.0, 1.0, ui::WHITE, "HULL");
        ui.slant_bar(10.0, 19.0, 92.0, 9.0, 7.0, 0.25 + 0.75 * wave, ui::RED, [50, 24, 24, 255]);
        ui.label(10.0, 32.0, 1.0, ui::WHITE, "BOOST");
        ui.slant_bar(10.0, 43.0, 62.0, 7.0, -5.0, part, ui::TEAL, [22, 44, 46, 255]);
        for n in 0..3 {
            ui.slant(84.0 + n as f32 * 9.0, 43.0, 6.0, 7.0, -5.0, if (n as f32) < wave * 3.0 { ui::GOLD } else { [70, 60, 40, 255] });
        }
        let (px, py) = (126.0, 28.0);
        ui.disc(px, py, 13.0, ui::INK);
        ui.disc(px, py, 11.0, [70, 60, 40, 255]);
        ui.pie(px, py, 11.0, 0.0, TURN * (self.clock * 0.3).fract(), ui::GOLD);
        ui.ring(px, py, 13.0, 1.0, [150, 142, 128, 255]);
    }
}

impl Play for Hooks {
    fn update(&mut self, scene: &mut Scene, _assets: &Assets, keys: &Keys, cam_angle: f32, dt: f32) {
        let mv = susuki::scene::screen_to_world(keys.mv, cam_angle);
        let to = [self.pos[0] + mv[0] * TOP * dt, self.pos[1] + mv[1] * TOP * dt];
        self.step(scene, to, dt);
    }

    fn auto(&mut self, scene: &mut Scene, _assets: &Assets, _cam_angle: f32, dt: f32) {
        let to = self.path(self.clock + dt);
        self.step(scene, to, dt);
    }

    fn done(&self) -> bool {
        self.clock >= LAP
    }

    fn report(&self, _cut: bool) -> bool {
        let mut ok = true;
        let mut check = |pass: bool, what: String| {
            println!("{}  {what}", if pass { "PASS" } else { "FAIL" });
            ok &= pass;
        };
        check(self.quads.0 > 100, format!("the HUD of dials and bars was drawn: {} quads in the last frame, {} at most", self.quads.0, self.quads.1));
        check(self.quads.1 < 4000, format!("round shapes stay cheap: at most {} quads a frame", self.quads.1));
        if let Some(d) = &self.director {
            check(d.frames > 0 && d.off[0] <= 0.71 && d.off[1] < 1e-5 && d.off[2] < 1e-5, format!("every frame was drawn from the game's own camera: {} frames, at worst {:.2} px, {:.6} rad and {:.6} of squash away (the engine draws from whole px)", d.frames, d.off[0], d.off[1], d.off[2]));
            check(d.sized || d.seen.view == [PICTURE.0 as f32, PICTURE.1 as f32], format!("the picture has the size the game asked for, or --size: {} x {}", d.seen.view[0], d.seen.view[1]));
            check(d.added > 0, format!("slices of an object that is in no scene were added to the frame: {} in the last", d.added));
            check(d.passes[0] == d.frames && d.passes[1] == d.frames, format!("the game's own pass was asked for at both stages of every frame: {} and {} times in {} frames", d.passes[0], d.passes[1], d.frames));
        }
        let ([w, h], px) = self.last_ui;
        match self.sharp {
            Some(_) => check(px >= 1.0 && px.fract() == 0.0, format!("the HUD is drawn at the window's resolution: {w} x {h} UI px, each {px} screen px")),
            None => check(px == 1.0, format!("the HUD is drawn into the picture: {w} x {h} px")),
        }
        ok
    }

    fn focus(&self) -> [f32; 2] {
        self.pos
    }

    fn camera(&self) -> Option<([f32; 2], f32)> {
        self.director.as_ref().map(|_| (self.directed().0, self.directed().1))
    }

    fn tilt(&self) -> Option<f32> {
        self.director.as_ref().map(|_| self.directed().2)
    }

    /// The director's camera turns by itself: Q and E are not needed for it.
    fn fixed_camera(&self) -> bool {
        self.director.is_some()
    }

    fn frame(&mut self, frame: &mut Frame) {
        let (at, angle, tilt) = self.directed();
        let (pos, clock) = (self.pos, self.clock);
        let Some(d) = &mut self.director else { return };
        // the camera the engine drew from against the one asked for
        let cam = frame.cam;
        d.seen = Seen { center: cam.center, angle: cam.angle, squash: cam.squash, view: cam.view, shake: cam.shake };
        let far = ((cam.center[0] - at[0]).powi(2) + (cam.center[1] - at[1]).powi(2)).sqrt();
        d.off = [d.off[0].max(far), d.off[1].max((cam.angle - angle).abs()), d.off[2].max((cam.squash - app::tilted(tilt).0).abs())];
        d.frames += 1;
        // the gunship flies over the driver, turned the way the driver goes; its slices go in with the scene's
        let ship = &mut d.escort.objects[0];
        (ship.pos, ship.alt, ship.turn) = (pos, 46.0 + 6.0 * (clock * 2.0).sin(), susuki::scene::facing(self.dir));
        d.escort.time = clock;
        d.escort.emit(frame.assets, frame.cam, frame.options, &mut d.slices);
        d.added = d.slices.len();
        frame.instances.extend_from_slice(&d.slices);
        // the light shader reads the driver's place from two numbers the streets leave unused
        [frame.globals.ground2[2], frame.globals.ground2[3]] = pos;
    }

    fn has_pass(&self) -> bool {
        self.director.is_some()
    }

    fn pass(&mut self, stage: Stage, encoder: &mut wgpu::CommandEncoder, views: &Views) {
        // the road ahead: the next six seconds of the driver's path, as a band on the ground
        let ahead: Vec<[f32; 2]> = (0..=48).map(|n| self.path(self.clock + n as f32 * 0.125)).collect();
        let Some(d) = &mut self.director else { return };
        let own = d.own.get_or_insert_with(|| Own::new(views.device));
        d.passes[stage as usize] += 1;
        let seen = d.seen;
        let mut corners: Vec<Corner> = Vec::new();
        let (from, attachments, depth) = match stage {
            Stage::Scene => {
                for (n, pair) in ahead.windows(2).enumerate() {
                    let (a, b) = (pair[0], pair[1]);
                    let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-3);
                    let side = [-(b[1] - a[1]) / len * 5.0, (b[0] - a[0]) / len * 5.0];
                    // every other piece, so it reads as a dashed line
                    if n % 2 == 1 {
                        continue;
                    }
                    let colour = [0.93, 0.75, 0.38, 1.0];
                    let quad = [[a[0] - side[0], a[1] - side[1]], [a[0] + side[0], a[1] + side[1]], [b[0] - side[0], b[1] - side[1]], [b[0] + side[0], b[1] + side[1]]].map(|p| Corner { at: seen.clip(p, 0.0), colour });
                    corners.extend([quad[0], quad[1], quad[2], quad[2], quad[1], quad[3]]);
                }
                (0, vec![views.colour, views.info], Some(views.depth))
            }
            Stage::Picture => {
                // a marker over the gunship, pointing down at it: flat red, whatever the light is
                let tip = seen.clip(d.escort.objects[0].pos, 92.0);
                let (w, h) = (10.0 / seen.view[0], 14.0 / seen.view[1]);
                let colour = [0.9, 0.2, 0.2, 1.0];
                corners.extend([[tip[0] - w, tip[1] + h], [tip[0] + w, tip[1] + h], tip].map(|at| Corner { at, colour }));
                (MAX_CORNERS, vec![views.picture], None)
            }
        };
        corners.truncate(MAX_CORNERS);
        // each stage has its own half of the buffer: both are written before either pass runs
        let from = (from * std::mem::size_of::<Corner>()) as u64;
        views.queue.write_buffer(&own.corners, from, bytemuck::cast_slice(&corners));
        let keep = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
        let attachments: Vec<_> = attachments.into_iter().map(|view| Some(wgpu::RenderPassColorAttachment { view, depth_slice: None, resolve_target: None, ops: keep })).collect();
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hooks"),
            color_attachments: &attachments,
            depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment { view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }), stencil_ops: None }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(if stage == Stage::Scene { &own.scene } else { &own.picture });
        pass.set_vertex_buffer(0, own.corners.slice(from..));
        pass.draw(0..corners.len() as u32, 0..1);
    }

    fn hud_scale(&self, window: [f32; 2], _picture_scale: f32) -> Option<f32> {
        self.sharp.map(|tall| if tall > 0.0 { (window[1] / tall).floor().max(1.0) } else { 1.0 })
    }

    fn ui(&mut self, ui: &mut Ui, _input: &UiInput) -> app::Ask {
        self.last_ui = (ui.size, ui.px);
        // something over a place in the world, which must stay there whatever the UI's px are
        let at = ui.over(self.pos, 30.0);
        let name = "DRIVER";
        ui.label(at[0] - (ui::width(name, 1.0) * 0.5).floor(), at[1] - 9.0, 1.0, ui::GOLD, name);
        ui.line([at[0], at[1]], ui.over(self.pos, 0.0), 1.0, ui::GOLD);
        self.hud(ui);
        self.quads = (ui.quads.len(), self.quads.1.max(ui.quads.len()));
        app::Ask::Nothing
    }

    fn stats(&self) -> String {
        format!("{:.0} px a second, {} moving things near", self.speed, self.near.len())
    }
}

fn make(args: &Args, assets: &Assets) -> Result<Setup, String> {
    build(args.scene.as_deref().unwrap_or("city"), args, assets)
}

/// The scene called `name`. Public for examples/lab, the browser test page, which shows these scenes too.
pub fn build(name: &str, args: &Args, assets: &Assets) -> Result<Setup, String> {
    let scene = Scene::city(assets, args.count.unwrap_or(2500), 7)?;
    let mut play = Hooks::new(args, &scene)?;
    match name {
        "city" => Ok(Setup { play: Some(Box::new(play)), ..Setup::new(scene) }),
        "director" => {
            let ship = assets.def("gunship").ok_or("the director needs an object called gunship")?;
            let sized = args.size_given;
            play.director = Some(Director { escort: Scene::single(ship, play.pos, 0.0, 0.0), slices: Vec::new(), own: None, seen: Seen::default(), frames: 0, added: 0, off: [0.0; 3], passes: [0; 2], sized });
            Ok(Setup { play: Some(Box::new(play)), lighting: Some(LIGHTING.to_string()), size: Some(PICTURE), ..Setup::new(scene) })
        }
        other => Err(format!("unknown scene {other}: there are city and director")),
    }
}

fn main() {
    app::main("Hooks", &format!("{HELP}{}", app::OPTIONS), &|_| false, &make);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hooks() -> Hooks {
        let near = (0..40).map(|n| [(n * 37 % 300) as f32 - 150.0, (n * 53 % 300) as f32 - 150.0]).collect();
        Hooks { pos: [0.0; 2], dir: [1.0, 0.0], speed: 150.0, clock: 3.0, world: [1000.0; 2], near, quads: (0, 0), sharp: None, last_ui: ([0.0; 2], 0.0), director: None }
    }

    /// The HUD is the same picture at any grain, only finer: every quad on the grid of screen px, inside the UI,
    /// and about as many screen px covered for the size. Prints what a frame of it costs: run with `--nocapture`.
    #[test]
    fn the_hud_is_drawn_on_the_grid_of_screen_px_at_any_grain() {
        let h = hooks();
        let mut covered = Vec::new();
        for px in [1.0f32, 2.0, 3.0, 4.0, 8.0] {
            let mut ui = Ui::default();
            let t = std::time::Instant::now();
            for _ in 0..200 {
                ui.clear_screen([480.0 * px, 270.0 * px], px, [0.0, 0.0, 480.0 * px, 270.0 * px], px);
                h.hud(&mut ui);
            }
            let ms = t.elapsed().as_secs_f32() * 1e3 / 200.0;
            assert_eq!(ui.size, [480.0, 270.0]);
            let mut area = 0.0;
            for q in ui.quads.iter().filter(|q| q.uv[2] == 0.0) {
                for v in q.rect {
                    assert!(((v * px).round() - v * px).abs() < 1e-3, "{:?} is off the grid at {px} screen px to the UI px", q.rect);
                }
                assert!(q.rect[0] >= 0.0 && q.rect[1] >= 0.0 && q.rect[0] + q.rect[2] <= 480.0 && q.rect[1] + q.rect[3] <= 270.0);
                area += q.rect[2] * q.rect[3];
            }
            println!("{px} screen px to the UI px ({} x {} window): {} quads, {ms:.3} ms a frame", 480.0 * px, 270.0 * px, ui.quads.len());
            covered.push(area);
        }
        for a in &covered {
            assert!((a - covered[0]).abs() < covered[0] * 0.03, "{covered:?}");
        }
    }

    /// The director's road and marker are put where the engine puts things: the camera's middle is the middle of
    /// the picture, and a height goes straight up the screen.
    #[test]
    fn a_place_in_the_world_goes_to_the_right_place_in_the_picture() {
        let seen = Seen { center: [100.0, 200.0], angle: 0.0, squash: 0.5, view: [400.0, 200.0], shake: [0.0; 2] };
        assert_eq!(seen.clip([100.0, 200.0], 0.0), [0.0, 0.0]);
        assert_eq!(seen.clip([200.0, 200.0], 0.0), [0.5, 0.0]);
        assert_eq!(seen.clip([100.0, 300.0], 0.0), [0.0, -0.5]);
        assert_eq!(seen.clip([100.0, 200.0], 50.0), [0.0, 0.5]);
        // a quarter turn of the camera brings what was east to the bottom of the picture
        let turned = Seen { angle: std::f32::consts::FRAC_PI_2, ..seen };
        let at = turned.clip([200.0, 200.0], 0.0);
        assert!(at[0].abs() < 1e-5 && (at[1] + 0.5).abs() < 1e-5, "{at:?}");
    }
}
