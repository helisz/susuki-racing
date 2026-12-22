//! Rainstrike, a six-district harbor brawler built with Susuki sprite stacks.
//! Run with `cargo run --release --example rainstrike`. Append `-- --bench`
//! to render the districts, menu and a scripted fight without opening a window.
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::{collections::HashSet, sync::Arc};
use susuki::{
    app,
    assets::{self, Assets},
    render::{self, Renderer},
    scene::{Camera, Options},
};
use web_time::Instant;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};
mod audio;
mod city;
mod combat;
mod pause;
mod sound;
use city::{Game, V};
use combat::Command;
const SIZE: (u32, u32) = (640, 360);
const VIEW: V = [SIZE.0 as f32, SIZE.1 as f32];
#[cfg(not(target_arch = "wasm32"))]
fn art() -> PathBuf {
    let local = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .join("../Resources/art");
    if local.is_dir() {
        local
    } else {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/rainstrike/art")
    }
}
fn gpu() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle())
}
fn renderer(
    a: &Assets,
    adapter: &wgpu::Adapter,
    d: wgpu::Device,
    q: wgpu::Queue,
    f: Option<wgpu::TextureFormat>,
) -> Renderer {
    Renderer::with_lighting(adapter, d, q, a, f, SIZE, include_str!("quay.wgsl")).unwrap()
}
struct Display {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    r: Renderer,
}
impl Display {
    #[cfg(not(target_arch = "wasm32"))]
    fn new(el: &ActiveEventLoop, a: &Assets) -> Self {
        let window = Arc::new(
            el.create_window(
                Window::default_attributes()
                    .with_title("Rainstrike")
                    .with_inner_size(winit::dpi::LogicalSize::new(1280, 720))
                    .with_min_inner_size(winit::dpi::LogicalSize::new(SIZE.0, SIZE.1)),
            )
            .unwrap(),
        );
        pollster::block_on(Self::init(window, a))
    }
    async fn init(window: Arc<Window>, a: &Assets) -> Self {
        let instance = gpu();
        let surface = instance.create_surface(window.clone()).unwrap();
        let (adapter, device, queue) = render::open_gpu(&instance, Some(&surface)).await.unwrap();
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .unwrap();
        config.format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| f.remove_srgb_suffix() == *f)
            .unwrap_or(config.format);
        config.present_mode = wgpu::PresentMode::AutoVsync;
        let r = renderer(a, &adapter, device, queue, Some(config.format));
        let mut display = Self {
            window,
            surface,
            config,
            r,
        };
        display.resize();
        display
    }
    fn resize(&mut self) {
        let s = self.window.inner_size();
        let c = &mut self.config;
        c.width = s.width.max(1);
        c.height = s.height.max(1);
        self.surface.configure(&self.r.device, c);
        let (w, h) = (c.width as f32, c.height as f32);
        let scale = (w / VIEW[0]).min(h / VIEW[1]);
        self.r.blit_area = Some([
            ((w - VIEW[0] * scale) * 0.5).max(0.),
            ((h - VIEW[1] * scale) * 0.5).max(0.),
            VIEW[0] * scale,
            VIEW[1] * scale,
        ]);
    }
}
struct App {
    player: sound::Player,
    menu: pause::Menu,
    pads: susuki::pad::Pads,
    pointer: Option<V>,
    right: bool,
    assets: std::rc::Rc<Assets>,
    #[cfg(target_arch = "wasm32")]
    pending: web::Pending,
    g: Game,
    display: Option<Display>,
    held: HashSet<KeyCode>,
    last: Instant,
}
impl App {
    fn menu_key(&mut self, k: KeyCode) {
        if self.g.paused {
            self.menu.key(k, &mut self.g, &mut self.player);
        } else if k == KeyCode::Escape {
            self.g.paused = true;
            self.menu = pause::Menu::default();
            self.held.clear();
            self.right = false;
            self.g.fight.cancel_inputs();
        }
    }
    fn new(a: Assets, g: Game) -> Self {
        Self {
            player: sound::Player::new(),
            menu: pause::Menu::default(),
            pads: susuki::pad::Pads::new(),
            pointer: None,
            right: false,
            assets: std::rc::Rc::new(a),
            #[cfg(target_arch = "wasm32")]
            pending: Default::default(),
            g,
            held: HashSet::new(),
            display: None,
            last: Instant::now(),
        }
    }
}
#[cfg(target_arch = "wasm32")]
fn main() {
    web::run();
}
impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        #[cfg(target_arch = "wasm32")]
        if self.display.is_none() {
            web::start(self, el);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.display = Some(Display::new(el, &self.assets));
            self.player.open();
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        #[cfg(target_arch = "wasm32")]
        if let Some(display) = self.pending.borrow_mut().take() {
            self.display = Some(display);
            web::ready();
        }
        if self.display.is_none() {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        if matches!(
            &event,
            WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    ..
                }
                | WindowEvent::Touch(_)
        ) {
            self.player.open();
        }
        #[cfg(target_arch = "wasm32")]
        let was_paused = self.g.paused;
        self.handle_event(el, event);
        #[cfg(target_arch = "wasm32")]
        if was_paused != self.g.paused {
            web::pause(self.g.paused);
        }
    }
    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(d) = &self.display {
            d.window.request_redraw();
        }
    }
}
impl App {
    fn handle_event(&mut self, el: &ActiveEventLoop, event: WindowEvent) {
        use KeyCode::*;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(_) => {
                self.menu.leave();
                self.pointer = None;
                self.display.as_mut().unwrap().resize();
            }
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                self.held.clear();
                self.g.fight.cancel_inputs();
                self.pointer = None;
                self.menu.leave();
                self.right = false;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let next = [position.x as f32, position.y as f32];
                let d = self.display.as_ref().unwrap();
                if self.g.paused {
                    self.menu.motion(
                        pause::picture(next, d.r.blit_area.unwrap()),
                        &mut self.player,
                    );
                } else if let Some(old) = self.pointer {
                    if self.right {
                        let w = d.config.width as f32;
                        self.g
                            .adjust((next[0] - old[0]) * 5. / w, (old[1] - next[1]) * 130. / w);
                    }
                }
                self.pointer = Some(next);
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if self.g.paused => {
                if state == ElementState::Released {
                    self.menu.release();
                } else if let Some(point) = self.pointer {
                    let area = self.display.as_ref().unwrap().r.blit_area.unwrap();
                    self.menu
                        .click(pause::picture(point, area), &mut self.g, &mut self.player);
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Right,
                state,
                ..
            } => self.right = !self.g.paused && state == ElementState::Pressed,
            WindowEvent::MouseWheel { delta, .. } if !self.g.paused => {
                let dy = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y * 3.,
                    winit::event::MouseScrollDelta::PixelDelta(v) => v.y as f32 * 0.12,
                };
                self.g.adjust(0., dy);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(k) = event.physical_key else {
                    return;
                };
                if event.state == ElementState::Released {
                    self.held.remove(&k);
                    return;
                }
                if event.repeat {
                    return;
                }
                if k == KeyM {
                    self.player.toggle();
                    return;
                }
                if self.g.paused || k == Escape {
                    self.menu_key(k);
                    return;
                }
                self.held.insert(k);
                match k {
                    KeyI => self.g.fight.press(Command::Disc),
                    KeyJ => self.g.fight.press(Command::Light),
                    KeyU => self.g.fight.press(Command::Grab),
                    KeyK => self.g.fight.press(Command::Heavy),
                    KeyL => self.g.fight.press(Command::Guard),
                    Space => self.g.fight.press(Command::Dodge),
                    Enter => self.g.visit(self.g.zone),
                    _ => {}
                }

                if let Some(i) = pause::NUMBERS.iter().position(|v| *v == k) {
                    self.g.visit(i);
                }
                if k == KeyC {
                    self.g.reset()
                }
                if k == KeyE && self.g.interact() {
                    self.player.console(self.g.zone);
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = now.duration_since(self.last).as_secs_f32().min(0.06);
                self.last = now;
                let pad = self.pads.poll();
                if pad.restart || self.g.paused && pad.secondary {
                    self.menu_key(Escape);
                } else if self.g.paused {
                    for (pressed, key) in [
                        (pad.up, ArrowUp),
                        (pad.down, ArrowDown),
                        (pad.left, ArrowLeft),
                        (pad.right, ArrowRight),
                        (pad.primary, Enter),
                    ] {
                        if pressed {
                            self.menu_key(key);
                            break;
                        }
                    }
                }
                if self.g.paused {
                    self.menu.tick(dt);
                }
                let down = |k| self.held.contains(&k) as u8 as f32;
                if !self.g.paused {
                    let dyaw = down(KeyR) - down(KeyQ);
                    let dtilt = down(KeyT) - down(KeyG);
                    if dyaw != 0. || dtilt != 0. {
                        self.g.adjust(dyaw * 1.52 * dt, dtilt * 36. * dt);
                    }
                    self.g.fight.light = self.held.contains(&KeyJ);
                    self.g.fight.guard = self.held.contains(&KeyL);
                    self.g.tick(
                        &self.assets,
                        [
                            down(KeyD).max(down(ArrowRight)) - down(KeyA).max(down(ArrowLeft)),
                            down(KeyS).max(down(ArrowDown)) - down(KeyW).max(down(ArrowUp)),
                        ],
                        down(ShiftLeft) + down(ShiftRight) > 0.,
                        dt,
                    );
                    for &cue in &self.g.fight.cues {
                        self.player.play(cue);
                    }
                }
                self.player.tick(dt);
                let d = self.display.as_mut().unwrap();
                match d.surface.get_current_texture() {
                    wgpu::CurrentSurfaceTexture::Success(t)
                    | wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                        paint(
                            &mut d.r,
                            &self.g,
                            &self.assets,
                            self.g.paused.then_some((&self.menu, &self.player)),
                            Some(&t.texture.create_view(&Default::default())),
                        );
                        d.r.queue.present(t);
                    }
                    wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                        d.resize()
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
fn paint(
    r: &mut Renderer,
    g: &Game,
    a: &Assets,
    menu: Option<(&pause::Menu, &sound::Player)>,
    view: Option<&wgpu::TextureView>,
) {
    let [angle, tilt] = g.views[g.zone];
    let (squash, spacing) = app::tilted(tilt);
    let cam = Camera {
        center: g.camera(),
        view: VIEW,
        angle,
        squash,
        shake: g.scene.shake.offset,
    };
    let mut globals = app::globals(a, &g.scene, &cam, true, true);
    globals.ground2 = [
        g.pos[0],
        g.pos[1],
        g.zone as f32,
        (g.until[g.zone] - g.scene.time).max(0.),
    ];
    let (mut objects, mut sprites, mut fx) = (vec![], vec![], vec![]);
    // the `_with` calls and `set_extras` are what let an object be see-through, tinted or tilted
    let mut extras = susuki::render::Extras::default();
    g.scene.emit_with(
        a,
        &cam,
        &Options {
            spacing: spacing.max(0.),
            top_first: true,
        },
        &mut objects,
        &mut extras,
    );
    // Keep the decorative city perimeter behind the play area when orbiting.
    let (sn, cs) = angle.sin_cos();
    objects.retain(|layer| {
        let [x, y] = layer.anchor;
        let outside = y == 165. || y == 1485. || x == 142. || x == 2058.;
        !outside || (x - cam.center[0]) * sn + (y - cam.center[1]) * cs < 0.
    });
    g.scene.emit_sprites_with(a, &cam, &mut sprites, &mut fx, &mut extras);
    r.set_extras(&extras);
    use susuki::ui::GOLD;
    let mut ui = susuki::ui::Ui::default();
    ui.clear(VIEW);
    ui.view = susuki::ui::View {
        center: cam.center,
        angle: cam.angle,
        squash: cam.squash,
        rise: spacing,
    };
    if !g.paused {
        g.fight.hud(&mut ui);
    }
    // Free roam has no credits screen. Show only the name on victory.
    if !g.paused && g.fight.active && g.fight.remaining() == 0 {
        ui.rect(255., 289., 130., 23., [5, 12, 24, 226]);
        ui.text(261., 295., 2., [222, 251, 255, 255], "RAIN");
        ui.text(309., 295., 2., [255, 67, 83, 255], "STRIKE");
    }
    if let Some((menu, player)) = menu {
        menu.draw(&mut ui, g, player);
    } else if g.near() && g.until[g.zone] <= g.scene.time {
        ui.rect(308., 318., 24., 16., [4, 14, 24, 235]);
        ui.centred(323., 1., GOLD, "[E]");
    }
    r.set_ui(&ui.quads);
    r.draw(&globals, &objects, &sprites, &fx, view.map(|v| (v, false)));
}
#[cfg(not(target_arch = "wasm32"))]
fn main() {
    let a = assets::load(&art(), None).unwrap();
    let mut g = Game::new(&a);
    let mut args = std::env::args().skip(1);
    if matches!(args.next().as_deref(), Some("--preview" | "--bench")) {
        let out = PathBuf::from(
            args.next()
                .unwrap_or_else(|| "out/rainstrike-preview".into()),
        );
        std::fs::create_dir_all(&out).unwrap();
        let (adapter, device, queue) = pollster::block_on(render::open_gpu(&gpu(), None)).unwrap();
        let mut r = renderer(&a, &adapter, device, queue, None);
        for i in 0..10 {
            g.visit(i % 6);
            if i >= 6 {
                g.views[g.zone] = [(i - 5) as f32 * 1.57, [18., 47., 70., 90.][i - 6]];
            }
            if i == 5 {
                g.until[5] = g.scene.time + 6.;
            }
            g.tick(&a, [0.; 2], false, 0.12);
            paint(&mut r, &g, &a, None, None);
            r.wait();
            app::save_shot(
                &out.join(format!("{}.png", i + 1)),
                &r.read_picture(),
                SIZE.0,
                SIZE.1,
                2,
            )
            .unwrap()
        }
        g.visit(0);
        g.reset();
        let mut player = sound::Player::new();
        let mut menu = pause::Menu::default();
        g.paused = true;
        for (name, key) in [
            ("pause", None),
            ("controls", Some(KeyCode::KeyC)),
            ("districts", Some(KeyCode::KeyD)),
        ] {
            if let Some(key) = key {
                menu.key(key, &mut g, &mut player);
            }
            paint(&mut r, &g, &a, Some((&menu, &player)), None);
            r.wait();
            app::save_shot(
                &out.join(format!("{name}.png")),
                &r.read_picture(),
                SIZE.0,
                SIZE.1,
                2,
            )
            .unwrap();
        }
        g.paused = false;
        // A reproducible input replay, using exactly the same simulation as live play.
        let record = args.next().as_deref() == Some("--reel");
        if record {
            std::fs::create_dir_all(out.join("reel")).unwrap();
        }
        let mut shot = None;
        for i in 0..390 {
            match i {
                84 => g.fight.press(Command::Guard),
                101 | 216 | 298 => g.fight.press(Command::Light),
                143 | 261 | 342 => g.fight.press(Command::Heavy),
                183 => g.fight.press(Command::Dodge),
                _ => {}
            }
            g.fight.light =
                (101..140).contains(&i) || (216..250).contains(&i) || (298..338).contains(&i);
            let input = if i == 20 || (183..214).contains(&i) {
                [1., 0.]
            } else {
                [0.; 2]
            };
            g.tick(&a, input, false, 1. / 60.);
            if g.fight.sound.take() == Some(7) && g.fight.kicking() && shot.is_none() {
                shot = Some(i + 3);
            }
            if shot == Some(i) || record && i % 2 == 0 {
                paint(&mut r, &g, &a, None, None);
                r.wait();
                let rgba = r.read_picture();
                if shot == Some(i) {
                    app::save_shot(&out.join("fight.png"), &rgba, SIZE.0, SIZE.1, 2).unwrap();
                    if !record {
                        break;
                    }
                }
                if record && i % 2 == 0 {
                    app::save_shot(
                        &out.join(format!("reel/{:03}.png", i / 2)),
                        &rgba,
                        SIZE.0,
                        SIZE.1,
                        1,
                    )
                    .unwrap();
                }
            }
        }
        assert!(shot.is_some(), "the scripted fight never reached the kick");
        println!("Rainstrike preview saved in {}", out.display());
        return;
    }
    EventLoop::new()
        .unwrap()
        .run_app(&mut App::new(a, g))
        .unwrap();
}
