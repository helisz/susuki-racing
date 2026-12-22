//! Rainstrike's two-column pause overlay, in the same picture pixels as the HUD.
use crate::{
    city::{Game, V},
    combat::COUNT,
    sound::{Channel, Player},
    VIEW,
};
use susuki::ui::{width, Colour, Ui};
use winit::keyboard::KeyCode::{self, *};

const PAPER: Colour = [222, 251, 255, 255];
const INK: Colour = [6, 14, 26, 255];
const SLATE: Colour = [34, 50, 72, 255];
const COOL: Colour = [159, 186, 208, 255];
const MINT: Colour = [108, 255, 220, 255];
const RED: Colour = [255, 80, 99, 255];
const GOLD: Colour = [255, 198, 72, 255];
const ACTIONS: [(&str, &str, KeyCode); 4] = [
    ("RESUME", "ESC", Escape),
    ("RESTART FIGHT", "R", KeyR),
    ("DISTRICTS", "D", KeyD),
    ("CONTROLS", "C", KeyC),
];
const DISTRICTS: [&str; 6] = [
    "STATION",
    "NIGHT MARKET",
    "FERRY",
    "ARCADE",
    "GARDEN",
    "AIR TAXI",
];
pub const NUMBERS: [KeyCode; 6] = [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6];
const MIX: [(Channel, &str, Colour); 3] = [
    (Channel::Master, "MASTER", PAPER),
    (Channel::Music, "MUSIC", MINT),
    (Channel::Effects, "EFFECTS", GOLD),
];
const TRACK: f32 = 399.;
const SPAN: f32 = 71.;

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
enum Page {
    #[default]
    Audio,
    Districts,
    Controls,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Action(usize),
    Right(usize),
    Radio,
}
use Focus::*;

#[derive(Default)]
pub struct Menu {
    page: Page,
    row: usize,
    right: Option<usize>,
    radio_hover: bool,
    drag: Option<Channel>,
    phase: f32,
}

// Keep the coordinates outside the picture unclamped so black bars never hit a button.
pub fn picture([x, y]: V, [left, top, w, h]: [f32; 4]) -> V {
    [(x - left) * VIEW[0] / w, (y - top) * VIEW[1] / h]
}
fn action_y(i: usize) -> f32 {
    108. + 28. * i as f32
}
fn district_y(i: usize) -> f32 {
    106. + 19. * i as f32
}
fn slider_y(i: usize) -> f32 {
    143. + 29. * i as f32
}

impl Menu {
    pub fn tick(&mut self, dt: f32) {
        self.phase = (self.phase + 9. * dt) % std::f32::consts::TAU;
    }
    pub fn release(&mut self) {
        self.drag = None;
    }
    pub fn leave(&mut self) {
        self.release();
        self.radio_hover = false;
    }
    fn hit(&self, [x, y]: V) -> Option<Focus> {
        if (134. ..506.).contains(&x) && (263. ..289.).contains(&y) {
            return Some(Radio);
        }
        if (134. ..308.).contains(&x) {
            return (0..ACTIONS.len())
                .find(|&i| (action_y(i)..action_y(i) + 24.).contains(&y))
                .map(Action);
        }
        if !(332. ..506.).contains(&x) {
            return None;
        }
        match self.page {
            Page::Audio => (0..MIX.len())
                .find(|&i| (slider_y(i) - y).abs() <= 11.)
                .map(Right),
            Page::Districts => (0..DISTRICTS.len())
                .find(|&i| (district_y(i)..district_y(i) + 16.).contains(&y))
                .map(Right),
            Page::Controls => None,
        }
    }
    fn focus(&mut self, hit: Option<Focus>) {
        self.radio_hover = hit == Some(Radio);
        match hit {
            Some(Action(i)) => {
                self.row = i;
                self.right = None;
            }
            Some(Right(i)) => self.right = Some(i),
            _ => {}
        }
    }
    pub fn motion(&mut self, point: V, player: &mut Player) {
        if let Some(channel) = self.drag {
            player.set_level(channel, (point[0] - TRACK) / SPAN);
        } else {
            self.focus(self.hit(point));
        }
    }
    pub fn click(&mut self, point: V, g: &mut Game, player: &mut Player) {
        let hit = self.hit(point);
        self.focus(hit);
        match hit {
            Some(Radio) => player.toggle(),
            Some(Right(i)) if self.page == Page::Audio => {
                if (TRACK - 6. ..=TRACK + SPAN + 6.).contains(&point[0]) {
                    self.drag = Some(MIX[i].0);
                    self.motion(point, player);
                }
            }
            Some(Action(_) | Right(_)) => self.key(Enter, g, player),
            None => {}
        }
    }
    fn switch(&mut self, page: Page, row: usize, zone: usize) {
        self.row = row;
        self.page = if self.page == page { Page::Audio } else { page };
        self.right = (self.page == Page::Districts).then_some(zone);
    }
    fn step(&mut self, down: bool) {
        let cycle = |i: usize, n: usize| (i + if down { 1 } else { n - 1 }) % n;
        if let Some(i) = self.right {
            self.right = Some(cycle(
                i,
                if self.page == Page::Audio {
                    MIX.len()
                } else {
                    DISTRICTS.len()
                },
            ));
        } else {
            self.row = cycle(self.row, ACTIONS.len());
        }
    }
    pub fn key(&mut self, mut k: KeyCode, g: &mut Game, player: &mut Player) {
        self.leave();
        if matches!(k, Enter | NumpadEnter | Space) {
            k = match self.right {
                None => ACTIONS[self.row].2,
                Some(i) if self.page == Page::Districts => NUMBERS[i],
                Some(_) => {
                    self.right = None;
                    return;
                }
            };
        }
        match k {
            Escape => g.paused = false,
            KeyR => {
                g.visit(g.zone);
                g.paused = false;
            }
            KeyD => self.switch(Page::Districts, 2, g.zone),
            KeyC => self.switch(Page::Controls, 3, g.zone),
            ArrowUp | KeyW => self.step(false),
            ArrowDown | KeyS => self.step(true),
            Tab | Backspace if self.right.is_some() => self.right = None,
            Tab | ArrowRight if self.right.is_none() => {
                self.right = match self.page {
                    Page::Audio => Some(0),
                    Page::Districts => Some(g.zone),
                    Page::Controls => None,
                }
            }
            ArrowLeft | ArrowRight => {
                if let Some(i) = self.right {
                    if self.page == Page::Audio {
                        let channel = MIX[i].0;
                        let delta = if k == ArrowRight { 0.05 } else { -0.05 };
                        player.set_level(channel, player.level(channel) + delta);
                    } else {
                        self.right = None;
                    }
                }
            }
            _ if self.page == Page::Districts => {
                if let Some(i) = NUMBERS.iter().position(|&n| n == k) {
                    g.visit(i);
                    g.paused = false;
                }
            }
            _ => {}
        }
    }

    pub fn draw(&self, u: &mut Ui, g: &Game, player: &Player) {
        u.dim(0.54);
        u.rect(120., 40., 408., 286., [3, 7, 14, 145]);
        u.rect(116., 36., 408., 286., [12, 22, 38, 253]);
        u.rect(116., 36., 408., 3., RED);
        for x in [134., 143.] {
            u.rect(x, 54., 6., 21., MINT);
        }
        u.text(160., 54., 3., PAPER, "PAUSED");
        u.text(290., 54., 1., MINT, &format!("DISTRICT {:02}", g.zone + 1));
        u.text(290., 68., 1., PAPER, DISTRICTS[g.zone]);
        let secs = g.scene.time as u32;
        let time = format!("{:02}:{:02}", secs / 60, secs % 60);
        u.text(506. - width(&time, 2.), 58., 2., PAPER, &time);
        let hp = g.fight.health();
        let hp_color = if hp <= 25 { RED } else { MINT };
        u.rect(134., 88., 372., 3., SLATE);
        u.rect(134., 88., (3.72 * hp as f32).round(), 3., hp_color);
        u.rect(319., 108., 1., 108., SLATE);
        for (i, &(label, key, _)) in ACTIONS.iter().enumerate() {
            let y = action_y(i);
            let selected = self.right.is_none() && self.row == i;
            let name = match (self.page, i) {
                (Page::Districts, 2) | (Page::Controls, 3) => "AUDIO MIX",
                _ => label,
            };
            u.rect(134., y, 174., 24., if selected { MINT } else { SLATE });
            if selected {
                u.rect(128., y + 6., 3., 12., MINT);
            }
            u.text(145., y + 9., 1., if selected { INK } else { PAPER }, name);
            u.rect(271., y + 5., 30., 14., INK);
            u.text(
                286. - (width(key, 1.) / 2.).floor(),
                y + 9.,
                1.,
                if selected { MINT } else { COOL },
                key,
            );
        }
        match self.page {
            Page::Controls => controls(u),
            Page::Districts => {
                for (i, name) in DISTRICTS.iter().enumerate() {
                    let y = district_y(i);
                    let selected = self.right == Some(i);
                    u.rect(332., y, 174., 16., if selected { MINT } else { SLATE });
                    let fg = if selected { INK } else { PAPER };
                    u.text(339., y + 5., 1., fg, &format!("{}  {}", i + 1, name));
                    if i == g.zone {
                        u.text(473., y + 5., 1., if selected { INK } else { MINT }, "HERE");
                    }
                }
            }
            Page::Audio => self.mix(u, player),
        }
        u.rect(134., 229., 372., 1., SLATE);
        u.text(134., 241., 1., COOL, "HEALTH");
        u.text(182., 241., 1., hp_color, &format!("{hp}%"));
        u.text(252., 241., 1., COOL, "RIVALS");
        let rivals = g.fight.remaining();
        u.text(300., 241., 1., PAPER, &format!("{rivals} / {}", COUNT - 1));
        let state = if hp == 0 {
            "DOWN"
        } else if rivals == 0 {
            "CLEARED"
        } else if g.fight.active {
            "IN COMBAT"
        } else {
            "FREE ROAM"
        };
        u.text(
            506. - width(state, 1.),
            241.,
            1.,
            if hp == 0 { RED } else { PAPER },
            state,
        );
        self.radio(u, player);
        u.text(134., 301., 1., PAPER, "RAIN");
        u.text(158., 301., 1., RED, "STRIKE");
        let help = match (self.page, self.right) {
            (Page::Audio, Some(_)) => "LEFT / RIGHT  ADJUST    ENTER  BACK",
            (Page::Districts, _) => "1-6  TRAVEL    D  BACK",
            (Page::Controls, _) => "C  BACK    ESC  RESUME",
            _ => "UP / DOWN  SELECT    ENTER  OK    TAB  MIX",
        };
        u.text(506. - width(help, 1.), 301., 1., COOL, help);
    }
    fn mix(&self, u: &mut Ui, player: &Player) {
        u.text(332., 111., 1., MINT, "AUDIO MIX");
        u.rect(396., 114., 110., 1., SLATE);
        for (i, &(channel, label, tint)) in MIX.iter().enumerate() {
            let y = slider_y(i);
            let level = player.level(channel);
            let off = channel == Channel::Music && !player.music_enabled();
            let color = if off { COOL } else { tint };
            u.rect(332., y - 11., 174., 22., INK);
            if self.right == Some(i) {
                u.frame(332., y - 11., 174., 22., MINT);
            }
            u.text(338., y - 3., 1., PAPER, label);
            let dx = (level * SPAN).round();
            u.rect(TRACK, y - 2., SPAN, 4., SLATE);
            u.rect(TRACK, y - 2., dx, 4., color);
            u.rect(TRACK + dx - 2., y - 5., 5., 10., color);
            u.rect(TRACK + dx, y - 3., 1., 6., INK);
            let value = if off {
                "OFF".into()
            } else {
                format!("{:.0}%", 100. * level)
            };
            u.text(
                502. - width(&value, 1.),
                y - 3.,
                1.,
                if off { RED } else { color },
                &value,
            );
        }
    }
    fn radio(&self, u: &mut Ui, player: &Player) {
        let enabled = player.music_enabled();
        let audible =
            enabled && player.level(Channel::Music) > 0. && player.level(Channel::Master) > 0.;
        let tint = if audible { MINT } else { COOL };
        u.rect(134., 263., 372., 26., INK);
        for i in 0..5 {
            let height = if audible {
                9. + (6. * (self.phase + 2.2 * i as f32).sin()).round()
            } else {
                2.
            };
            u.rect(143. + 3. * i as f32, 283. - height, 2., height, tint);
        }
        u.text(169., 273., 1., tint, "RADIO");
        u.text(214., 273., 1., PAPER, "DIGITAL EMPIRE");
        u.rect(
            422.,
            263.,
            84.,
            26.,
            if self.radio_hover { MINT } else { SLATE },
        );
        u.text(
            429.,
            273.,
            1.,
            if self.radio_hover { INK } else { PAPER },
            if enabled {
                "[M] MUSIC ON"
            } else {
                "[M] MUSIC OFF"
            },
        );
    }
}
fn controls(u: &mut Ui) {
    for (i, (key, label)) in [
        ("WASD", "MOVE / SHIFT RUN"),
        ("J / K", "COMBO / KICK"),
        ("U / I", "THROW / DISC"),
        ("L", "PARRY / HOLD GUARD"),
        ("SPACE", "DODGE"),
        ("E", "INTERACT"),
        ("Q / R", "ORBIT"),
        ("T / G", "TILT"),
        ("C", "RESET CAMERA"),
        ("1 - 6", "CHANGE DISTRICT"),
        #[cfg(target_arch = "wasm32")]
        ("F", "FULLSCREEN"),
    ]
    .iter()
    .enumerate()
    {
        let y = 104. + 11. * i as f32;
        u.text(333., y, 1., MINT, key);
        u.text(380., y, 1., PAPER, label);
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    fn paused() -> (Menu, Game, Player) {
        let assets = susuki::assets::load(&crate::art(), None).unwrap();
        let mut g = Game::new(&assets);
        g.paused = true;
        (Menu::default(), g, Player::new())
    }

    #[test]
    fn controls_resume_and_restart() {
        let (mut menu, mut g, mut p) = paused();
        g.visit(4);
        g.fight.active = true;
        let view = g.views[4];
        menu.key(ArrowUp, &mut g, &mut p);
        menu.key(Enter, &mut g, &mut p);
        assert_eq!(menu.page, Page::Controls);
        assert!(g.paused);
        assert_eq!(menu.hit([TRACK, 143.]), None);
        menu.key(KeyC, &mut g, &mut p);
        assert_eq!(menu.page, Page::Audio);
        menu.key(ArrowDown, &mut g, &mut p);
        menu.key(Enter, &mut g, &mut p);
        assert!(!g.paused && g.fight.active);
        g.paused = true;
        menu.click([165., 150.], &mut g, &mut p);
        assert!(!g.paused && !g.fight.active);
        assert_eq!(g.zone, 4);
        assert_eq!(g.views[4], view);
    }

    #[test]
    fn districts_by_pointer_and_keys() {
        let (mut menu, mut g, mut p) = paused();
        menu.click([140., 170.], &mut g, &mut p);
        assert_eq!(menu.page, Page::Districts);
        menu.click([390., district_y(5) + 6.], &mut g, &mut p);
        assert!(!g.paused);
        assert_eq!(g.zone, 5);
        g.paused = true;
        let mut menu = Menu::default();
        for key in [KeyD, ArrowDown, Enter] {
            menu.key(key, &mut g, &mut p);
        }
        assert!(!g.paused);
        assert_eq!(g.zone, 0);
    }

    #[test]
    fn letterbox_drag_release_and_keyboard_mix() {
        let (mut menu, mut g, mut p) = paused();
        let area = [160., 60., 1280., 720.];
        assert_eq!(menu.hit(picture([70., 300.], area)), None);
        let master = p.level(Channel::Master);
        menu.click(picture([958., 404.], area), &mut g, &mut p);
        assert_eq!(p.level(Channel::Music), 0.);
        menu.motion([800., 230.], &mut p);
        assert_eq!(p.level(Channel::Music), 1.);
        menu.release();
        menu.motion([190., 121.], &mut p);
        assert_eq!(p.level(Channel::Music), 1.);
        menu.click([480., 276.], &mut g, &mut p);
        assert!(!p.music_enabled());
        for key in [Tab, ArrowUp, ArrowLeft, Enter] {
            menu.key(key, &mut g, &mut p);
        }
        assert!((p.level(Channel::Effects) - 0.2).abs() < 0.0001);
        assert_eq!(p.level(Channel::Master), master);
        assert!(g.paused);
    }
}
