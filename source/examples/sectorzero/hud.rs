//! Sector Zero's UI: health and armour, coins and kills, wave, weapon bar, dash and flashlight state, enemy health
//! bars, the wave banner, the crosshair, and the title, pause, options, controls, won and lost screens.

use crate::game::{WEAPONS, WEAPON_COUNT};
use crate::settings::Settings;
use susuki::app::Ask;
use susuki::ui::{self, heading, Colour, Did, Item, Menu, Ui, UiInput, DIM, GOLD, TEAL, WHITE};

const CYAN: Colour = [104, 236, 255, 255];
const GREEN: Colour = [120, 226, 132, 255];
const ORANGE: Colour = [255, 168, 72, 255];
const BLUE: Colour = [96, 166, 232, 255];
const PANEL: Colour = [10, 14, 22, 190];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Title,
    Playing,
    Paused,
    Options,
    Controls,
    Won,
    Lost,
}

/// How the fight stands, as the HUD shows it.
#[derive(Default)]
pub struct Standing {
    /// 0..1.
    pub hp: f32,
    /// 0..1.
    pub armor: f32,
    pub hp_num: f32,
    pub armor_num: f32,
    pub coins: u32,
    pub kills: u32,
    pub wave: usize,
    pub waves: usize,
    pub foes: usize,
    pub weapon: usize,
    pub ammo: [u32; WEAPON_COUNT],
    /// How ready the dash is, 0..1.
    pub dash_ready: f32,
    pub flashlight: bool,
    /// Red screen flash after the marine is hit, 1 fading to 0.
    pub hurt: f32,
    pub message: Option<(String, f32)>,
    /// The game is over: won, and seconds since it ended.
    pub over: Option<(bool, f32)>,
    /// Every living alien's place, for the crosshair's "on a foe" colour.
    pub foes_at: Vec<[f32; 2]>,
    /// Hurt or big aliens: where, how much health is left 0..1, and whether it is big.
    pub bars: Vec<([f32; 2], f32, bool)>,
    /// The mouse pointer in picture px.
    pub reticle: Option<[f32; 2]>,
    pub recoil: f32,
}

const CAN_QUIT: bool = !cfg!(target_arch = "wasm32");

fn menu(screen: Screen, s: &Settings) -> Menu {
    let quit = |mut items: Vec<&'static str>| {
        if CAN_QUIT {
            items.push("Quit");
        }
        items
    };
    match screen {
        Screen::Title => Menu::list("SECTOR ZERO", &quit(vec!["Start", "Controls", "Options"])),
        Screen::Paused => Menu::list("PAUSED", &quit(vec!["Resume", "Controls", "Options", "Start again"])),
        Screen::Won => Menu::list("SECTOR CLEARED", &quit(vec!["Play again", "Options"])),
        Screen::Lost => Menu::list("YOU DIED", &quit(vec!["Try again", "Controls", "Options"])),
        Screen::Options => Menu::new(
            "OPTIONS",
            vec![
                Item::Slider("Master volume".to_string(), s.master),
                Item::Slider("Fight sounds".to_string(), s.effects),
                Item::Switch("Screen shake".to_string(), s.shake),
                Item::Button("Back".to_string()),
            ],
        ),
        Screen::Controls | Screen::Playing => Menu::list("", &[]),
    }
}

const CONTROLS: [(&[&str], &str, &str); 8] = [
    (&["W", "A", "S", "D"], "Move", "or arrow keys"),
    (&["MOUSE"], "Aim", "the flashlight follows"),
    (&["LMB", "J"], "Fire", "hold to keep firing"),
    (&["SPACE", "SHIFT"], "Dash", "pass through bites and acid"),
    (&["Q", "E"], "Switch gun", "previous / next"),
    (&["F", "RMB"], "Flashlight", "on / off"),
    (&["M"], "Sound", "on / off"),
    (&["Esc"], "Pause", ""),
];

pub struct Hud {
    pub screen: Screen,
    from: Screen,
    menu: Menu,
    pub settings: Settings,
    pub muted: bool,
    pub unmute: bool,
    pub ticks: usize,
    pub takes: usize,
    shown_hp: f32,
    shown_armor: f32,
    age: f32,
    time: f32,
}

impl Hud {
    pub fn new(screen: Screen, settings: Settings) -> Hud {
        Hud {
            screen,
            from: Screen::Title,
            menu: menu(screen, &settings),
            settings,
            muted: false,
            unmute: false,
            ticks: 0,
            takes: 0,
            shown_hp: 1.0,
            shown_armor: 1.0,
            age: 0.0,
            time: 0.0,
        }
    }

    /// The screen that says what the game behind is doing.
    pub fn base(&self) -> Screen {
        if matches!(self.screen, Screen::Options | Screen::Controls) {
            self.from
        } else {
            self.screen
        }
    }

    fn go(&mut self, screen: Screen) {
        if matches!(screen, Screen::Options | Screen::Controls) {
            self.from = self.base();
        }
        let left = std::mem::replace(&mut self.screen, screen);
        self.menu = menu(screen, &self.settings);
        self.age = 0.0;
        let name = match left {
            Screen::Options => "Options",
            Screen::Controls => "Controls",
            _ => return,
        };
        self.settings.flush();
        if let Some(n) = (0..self.menu.items.len()).find(|&n| self.menu.name(n) == name) {
            self.menu.choose(n);
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, input: &UiInput, now: &Standing) -> Ask {
        let dt = input.dt;
        self.time += dt;
        self.age += dt;
        self.settings.tick(dt);

        let was = self.screen;
        match self.screen {
            Screen::Playing => match now.over {
                Some((won, t)) if t > 1.6 => self.go(if won { Screen::Won } else { Screen::Lost }),
                _ if input.back => self.go(Screen::Paused),
                _ => {}
            },
            Screen::Paused if input.back => self.go(Screen::Playing),
            Screen::Options | Screen::Controls if input.back => {
                self.takes += 1;
                self.go(self.from);
            }
            _ => {}
        }

        if self.base() != Screen::Title {
            self.state(ui, now, dt);
        }
        if self.screen == Screen::Playing {
            self.weapons(ui, now, dt);
            self.banner(ui, now);
            self.reticle(ui, now);
            return Ask::Nothing;
        }

        let dark = if self.base() == Screen::Title && self.screen == Screen::Title { 0.35 } else { 0.55 };
        ui.dim(dark);
        let (w, h) = (ui.size[0], ui.size[1]);
        ui.fade([0.0, 0.0, w, (h * 0.35).round()], [8, 8, 14, 255], 0.7, 0.0, true);
        ui.fade([0.0, h - (h * 0.35).round(), w, (h * 0.35).round()], [8, 8, 14, 255], 0.0, 0.8, true);
        let input = if was == self.screen { *input } else { UiInput { dt, ..UiInput::default() } };
        if self.screen == Screen::Controls {
            self.controls(ui);
            if input.accept || input.click {
                self.takes += 1;
                self.go(self.from);
            }
            return Ask::Nothing;
        }

        let did = self.menu.step(&input, ui.size);
        self.menu.draw(ui);
        if self.screen == Screen::Title {
            ui.centred(h - 42.0, 1.0, GOLD, "BIO-PURGE // LAB 07 // CONTAINMENT");
            ui.centred(h - 27.0, 1.0, DIM, "WASD move  |  Mouse aim  |  LMB fire  |  Space dash");
            ui.centred(h - 16.0, 1.0, DIM, "Q/E guns  |  F light  |  Esc pause");
        }
        self.foot(ui);
        match did {
            Some(Did::Moved) => self.ticks += 1,
            Some(Did::Set(n)) => {
                self.ticks += 1;
                self.set(n);
            }
            Some(Did::Took(n)) => {
                self.takes += 1;
                match (self.screen, self.menu.name(n)) {
                    (_, "Quit") => return Ask::Quit,
                    (_, "Options") => self.go(Screen::Options),
                    (_, "Controls") => self.go(Screen::Controls),
                    (Screen::Options, _) => self.go(self.from),
                    (Screen::Title, _) | (_, "Resume") => self.go(Screen::Playing),
                    _ => {
                        self.settings.flush();
                        return Ask::Restart;
                    }
                }
            }
            None => {}
        }
        Ask::Nothing
    }

    fn set(&mut self, n: usize) {
        let s = &mut self.settings;
        match (n, &self.menu.items[n]) {
            (0, Item::Slider(_, v)) => s.master = *v,
            (1, Item::Slider(_, v)) => s.effects = *v,
            (2, Item::Switch(_, on)) => s.shake = *on,
            _ => {}
        }
        self.unmute |= n < 2;
        s.changed();
    }

    fn foot(&self, ui: &mut Ui) {
        let y = ui.size[1] - 12.0;
        let set: &[(&[&str], &str)] = if self.screen == Screen::Options {
            &[(&["W", "S"], "choose"), (&["A", "D"], "change"), (&["Esc"], "back")]
        } else {
            &[(&["W", "S"], "choose"), (&["ENTER"], "select")]
        };
        let wide = |(keys, what): &(&[&str], &str)| keys.iter().map(|k| ui::key_width(k) + 1.0).sum::<f32>() + 3.0 + ui::width(what, 1.0);
        let all = set.iter().map(wide).sum::<f32>() + (set.len() as f32 - 1.0) * 12.0;
        let mut x = ((ui.size[0] - all) * 0.5).floor();
        for part in set {
            let end = x + wide(part);
            for k in part.0 {
                x += ui.key(x, y, k) + 1.0;
            }
            ui.label(x + 3.0, y + 2.0, 1.0, DIM, part.1);
            x = end + 12.0;
        }
        if self.muted {
            ui.centred(y - 12.0, 1.0, GOLD, "Sound is off: M turns it on");
        }
    }

    fn controls(&self, ui: &mut Ui) {
        let before = ui.alpha;
        ui.alpha = (self.age / 0.16).min(1.0);
        let pitch = 13.0f32.min(((ui.size[1] - 56.0) / CONTROLS.len() as f32).floor()).max(11.0);
        let top = ((ui.size[1] - 56.0 - pitch * CONTROLS.len() as f32) * 0.5).max(2.0).floor();
        heading(ui, top, 2.0, "CONTROLS");
        let (keys, names, notes) = (104.0, 86.0, 31.0 * ui::ADVANCE);
        let full = keys + names + notes <= ui.size[0] - 12.0;
        let w = keys + names + if full { notes } else { 0.0 };
        let left = ((ui.size[0] - w) * 0.5).floor();
        for (n, (caps, name, note)) in CONTROLS.iter().enumerate() {
            let y = top + 34.0 + n as f32 * pitch;
            let mut x = left + keys - 8.0 - caps.iter().map(|k| ui::key_width(k) + 1.0).sum::<f32>();
            for k in *caps {
                x += ui.key(x, y, k) + 1.0;
            }
            ui.label(left + keys, y + 2.0, 1.0, GOLD, name);
            if full {
                ui.label(left + keys + names, y + 2.0, 1.0, WHITE, note);
            }
        }
        let x = ((ui.size[0] + w) * 0.5).floor() - 24.0 - ui::key_width("Esc");
        let cap = ui.key(x - 4.0, ui.size[1] - 16.0, "Esc");
        ui.label(x + cap, ui.size[1] - 14.0, 1.0, DIM, "back");
        ui.alpha = before;
    }

    /// Draws the corner HUD, enemy bars, low-health vignette and hurt flash. Shown also behind pause and menus.
    fn state(&mut self, ui: &mut Ui, now: &Standing, dt: f32) {
        for (at, part, big) in &now.bars {
            let p = ui.over(*at, if *big { 34.0 } else { 25.0 });
            let w = if *big { 26.0 } else { 14.0 };
            ui.rect(p[0] - w * 0.5 - 1.0, p[1] - 1.0, w + 2.0, 5.0, [8, 10, 14, 200]);
            ui.bar(p[0] - w * 0.5, p[1], w, 3.0, *part, if *big { ORANGE } else { [226, 84, 72, 255] }, [44, 22, 26, 255]);
        }

        if self.screen == Screen::Playing || self.screen == Screen::Paused {
            // hurt flash: a red wash over the whole picture
            if now.hurt > 0.01 {
                ui.rect(0.0, 0.0, ui.size[0], ui.size[1], [190, 28, 28, (now.hurt * 70.0) as u8]);
            }
            // near death the edges of the picture beat red
            if now.hp > 0.0 && now.hp < 0.3 {
                let beat = 0.2 + 0.14 * (self.time * 6.0).sin();
                let (w, h) = (ui.size[0], ui.size[1]);
                for (area, from, to, down) in [([0.0, 0.0, 34.0, h], beat, 0.0, false), ([w - 34.0, 0.0, 34.0, h], 0.0, beat, false), ([0.0, 0.0, w, 22.0], beat, 0.0, true), ([0.0, h - 22.0, w, 22.0], 0.0, beat, true)] {
                    ui.fade(area, [200, 30, 30, 255], from, to, down);
                }
            }
        }

        // health and armour, top left
        self.shown_hp = if now.hp >= self.shown_hp { now.hp } else { (self.shown_hp - 0.7 * dt).max(now.hp) };
        self.shown_armor = if now.armor >= self.shown_armor { now.armor } else { (self.shown_armor - 0.8 * dt).max(now.armor) };
        let (x, y) = (7.0, 7.0);
        ui.rect(x - 3.0, y - 3.0, 158.0, 28.0, PANEL);
        ui.label(x, y + 1.0, 1.0, DIM, "HP");
        let hcol: Colour = if now.hp > 0.5 { GREEN } else if now.hp > 0.25 { GOLD } else { [230, 82, 68, 255] };
        ui.bar(x + 20.0, y, 104.0, 7.0, self.shown_hp.max(0.0), [236, 222, 196, 255], [50, 22, 26, 255]);
        ui.bar(x + 20.0, y, 104.0, 7.0, now.hp.clamp(0.0, 1.0), hcol, [50, 22, 26, 255]);
        let hp_text = format!("{:.0}", now.hp_num.max(0.0));
        ui.label(x + 128.0, y, 1.0, WHITE, &hp_text);
        ui.label(x, y + 11.0, 1.0, DIM, "ARM");
        ui.bar(x + 20.0, y + 11.0, 104.0, 5.0, self.shown_armor.max(0.0), [218, 230, 240, 255], [24, 34, 48, 255]);
        ui.bar(x + 20.0, y + 11.0, 104.0, 5.0, now.armor.clamp(0.0, 1.0), BLUE, [24, 34, 48, 255]);
        let arm_text = format!("{:.0}", now.armor_num.max(0.0));
        ui.label(x + 128.0, y + 10.0, 1.0, WHITE, &arm_text);

        // top right: coins, kills, wave, hostiles
        let right = ui.size[0] - 7.0;
        let rows: [(String, Colour); 4] = [
            (format!("COINS {}", now.coins), GOLD),
            (format!("KILLS {}", now.kills), WHITE),
            (format!("WAVE {}/{}", now.wave + 1, now.waves), CYAN),
            (format!("HOSTILES {}", now.foes), if now.foes == 0 { DIM } else { [230, 120, 100, 255] }),
        ];
        let widest = rows.iter().map(|(t, _)| ui::width(t, 1.0)).fold(54.0f32, f32::max);
        ui.rect(right - widest - 5.0, y - 3.0, widest + 11.0, 43.0, PANEL);
        for (n, (text, col)) in rows.iter().enumerate() {
            ui.label(right - ui::width(text, 1.0), y + n as f32 * 10.0, 1.0, *col, text);
        }
    }

    /// The weapon bar, dash meter and flashlight state along the bottom.
    fn weapons(&mut self, ui: &mut Ui, now: &Standing, _dt: f32) {
        let (w, h) = (ui.size[0], ui.size[1]);
        let (bw, bh, pitch) = (58.0, 24.0, 62.0);
        let total = pitch * (WEAPON_COUNT as f32 - 1.0) + bw;
        let left = ((w - total) * 0.5).floor();
        let top = h - bh - 12.0;
        ui.fade([0.0, top - 14.0, w, h - top + 14.0], [8, 10, 16, 255], 0.0, 0.6, true);

        // dash meter, left of the guns
        let dx = left - 62.0;
        ui.label(dx, top + 1.0, 1.0, DIM, "DASH");
        let ready = now.dash_ready.clamp(0.0, 1.0);
        ui.bar(dx, top + 11.0, 46.0, 5.0, ready, if ready >= 1.0 { CYAN } else { [74, 110, 128, 255] }, [22, 30, 42, 255]);
        ui.label(dx, top + 19.0, 1.0, if ready >= 1.0 { TEAL } else { DIM }, if ready >= 1.0 { "READY" } else { "WAIT" });

        // flashlight state, right of the guns
        let fx = left + total + 12.0;
        ui.label(fx, top + 1.0, 1.0, DIM, "LIGHT");
        let (txt, col): (String, Colour) = if now.flashlight { ("ON".to_string(), GOLD) } else { ("OFF".to_string(), DIM) };
        ui.label(fx, top + 11.0, 1.0, col, &txt);
        ui.rect(fx, top + 20.0, 22.0, 2.0, if now.flashlight { GOLD } else { [70, 74, 82, 255] });

        // Q / E hints
        ui.key(left - 20.0, top + 3.0, "Q");
        ui.key(left + total + 42.0, top + 3.0, "E");

        for n in 0..WEAPON_COUNT {
            let x = left + n as f32 * pitch;
            let active = n == now.weapon;
            let wp = WEAPONS[n];
            let empty = wp.ammo_max > 0 && now.ammo[n] == 0;
            ui.rect(x, top, bw, bh, if active { [34, 54, 72, 235] } else { [12, 16, 24, 220] });
            ui.frame(x, top, bw, bh, if active { CYAN } else { [64, 72, 86, 255] });
            if active {
                ui.rect(x + 1.0, top + 1.0, bw - 2.0, 2.0, CYAN);
            }
            let name_col = if active { WHITE } else if empty { [126, 82, 82, 255] } else { DIM };
            ui.label(x + 4.0, top + 5.0, 1.0, name_col, wp.short);
            let ammo_text = if wp.ammo_max == 0 { "INF".to_string() } else { format!("{}", now.ammo[n]) };
            let ammo_col = if empty { [210, 90, 80, 255] } else if active { [255, 232, 170, 255] } else { [168, 164, 152, 255] };
            ui.label(x + 4.0, top + 14.0, 1.0, ammo_col, &ammo_text);
            if wp.ammo_max > 0 {
                let cap = format!("/{}", wp.ammo_max);
                ui.label(x + bw - 4.0 - ui::width(&cap, 1.0), top + 14.0, 1.0, [104, 104, 100, 255], &cap);
            }
        }
    }

    fn banner(&self, ui: &mut Ui, now: &Standing) {
        let Some((text, t)) = &now.message else { return };
        let w = ui::width(text, 1.0) + 20.0;
        let x = ((ui.size[0] - w) * 0.5).floor();
        let y = 40.0;
        let alpha = (t / 0.35).min(1.0).max(0.0);
        let before = ui.alpha;
        ui.alpha = alpha;
        ui.rect(x, y - 4.0, w, 16.0, [10, 14, 22, 225]);
        ui.frame(x, y - 4.0, w, 16.0, [150, 122, 66, 255]);
        ui.text(x + 10.0, y, 1.0, [255, 228, 156, 255], text);
        ui.alpha = before;
    }

    fn reticle(&self, ui: &mut Ui, now: &Standing) {
        let Some(p) = now.reticle else { return };
        let mut on_foe = false;
        for at in &now.foes_at {
            let sp = ui.over(*at, 10.0);
            let d = ((sp[0] - p[0]).powi(2) + (sp[1] - p[1]).powi(2)).sqrt();
            if d < 20.0 {
                on_foe = true;
                break;
            }
        }
        let col: Colour = if on_foe { [255, 112, 96, 255] } else { CYAN };
        let gap = 3.0 + now.recoil * 4.0;
        let len = 5.0;
        let (x, y) = (p[0].floor(), p[1].floor());
        ui.rect(x, y - gap - len, 1.0, len, col);
        ui.rect(x, y + gap, 1.0, len, col);
        ui.rect(x - gap - len, y, len, 1.0, col);
        ui.rect(x + gap, y, len, 1.0, col);
        ui.rect(x, y, 1.0, 1.0, col);
        if on_foe {
            let r = 8.0 + now.recoil * 2.0;
            ui.rect(x - r, y - r, 2.0, 2.0, col);
            ui.rect(x + r, y - r, 2.0, 2.0, col);
            ui.rect(x - r, y + r, 2.0, 2.0, col);
            ui.rect(x + r, y + r, 2.0, 2.0, col);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::WEAPONS;
    use crate::settings::Settings;

    fn standing() -> Standing {
        Standing {
            hp: 0.8,
            armor: 0.5,
            hp_num: 80.0,
            armor_num: 30.0,
            coins: 7,
            kills: 3,
            wave: 0,
            waves: 3,
            foes: 4,
            weapon: 1,
            ammo: [0, 24, 120, 5],
            dash_ready: 1.0,
            flashlight: true,
            ..Standing::default()
        }
    }

    fn ui_at(w: f32, h: f32) -> Ui {
        let mut ui = Ui::default();
        ui.clear([w, h]);
        ui.view = susuki::ui::View { center: [560.0, 360.0], angle: 0.0, squash: 0.5, rise: 1.0 };
        ui
    }

    #[test]
    fn title_menu_starts_the_game_on_accept() {
        let mut hud = Hud::new(Screen::Title, Settings::default());
        let mut ui = ui_at(640.0, 360.0);
        let ask = hud.draw(&mut ui, &UiInput { accept: true, dt: 1.0 / 60.0, ..UiInput::default() }, &standing());
        assert!(matches!(ask, Ask::Nothing));
        assert_eq!(hud.screen, Screen::Playing);
    }

    #[test]
    fn pause_and_resume_with_back() {
        let mut hud = Hud::new(Screen::Playing, Settings::default());
        let mut ui = ui_at(640.0, 360.0);
        let mut input = UiInput { dt: 1.0 / 60.0, ..UiInput::default() };
        input.back = true;
        hud.draw(&mut ui, &input, &standing());
        assert_eq!(hud.screen, Screen::Paused);
        hud.draw(&mut ui, &input, &standing());
        assert_eq!(hud.screen, Screen::Playing);
    }

    #[test]
    fn game_over_goes_to_won_or_lost_after_a_moment() {
        let mut hud = Hud::new(Screen::Playing, Settings::default());
        let mut ui = ui_at(640.0, 360.0);
        let mut now = standing();
        now.over = Some((true, 0.5));
        let input = UiInput { dt: 1.0 / 60.0, ..UiInput::default() };
        hud.draw(&mut ui, &input, &now);
        assert_eq!(hud.screen, Screen::Playing);
        now.over = Some((true, 2.0));
        hud.draw(&mut ui, &input, &now);
        assert_eq!(hud.screen, Screen::Won);
        let mut hud = Hud::new(Screen::Lost, Settings::default());
        let ask = hud.draw(&mut ui, &UiInput { accept: true, dt: 1.0 / 60.0, ..UiInput::default() }, &now);
        assert!(matches!(ask, Ask::Restart));
    }

    #[test]
    fn weapon_bar_fits_the_smallest_picture() {
        // 640 x 360 is the window's picture at scale 2; the bar is 244 px wide with room for dash and light.
        let mut hud = Hud::new(Screen::Playing, Settings::default());
        let mut ui = ui_at(640.0, 360.0);
        let now = standing();
        hud.draw(&mut ui, &UiInput { dt: 1.0 / 60.0, ..UiInput::default() }, &now);
        for q in &ui.quads {
            assert!(q.rect[0] >= -1.0 && q.rect[1] >= -1.0, "quad off the top/left: {:?}", q.rect);
            assert!(q.rect[0] + q.rect[2] <= 641.0 && q.rect[1] + q.rect[3] <= 361.0, "quad off the bottom/right: {:?}", q.rect);
        }
        assert!(WEAPONS.len() == WEAPON_COUNT);
    }
}
