//! The field's UI. While playing: health and spirit, what is left of the bandits, a bar with the player's abilities
//! (its key, and whether it is ready), and tips that show each ability the first time it would help. Around that:
//! the title, pause, options, controls and end screens.

use crate::game::SPIRIT;
use crate::settings::Settings;
use susuki::app::Ask;
use susuki::ui::{self, heading, Colour, Did, Item, Menu, Ui, UiInput, DIM, GOLD, INK, RED, TEAL, WHITE};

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
    pub health: f32,
    pub foes: usize,
    pub foes_at_start: usize,
    /// 0 to `game::SPIRIT`.
    pub spirit: f32,
    /// How near each ability is to being ready, 0..1, in the order of `SLOTS`.
    pub ready: [f32; 5],
    /// What happened since the last frame: abilities used, one asked for without spirit, a cut landed, a blow
    /// turned aside; and whether the player is running.
    pub used: [bool; 5],
    pub refused: bool,
    pub landed: bool,
    pub turned: bool,
    pub running: bool,
    /// Where a bandit stands who is about to cut the player, px to the nearest one, and how many are close by.
    pub threat: Option<[f32; 2]>,
    pub near: f32,
    pub crowd: usize,
    /// Bandits who have been hurt: where, and how much health is left, 0..1.
    pub hurt: Vec<([f32; 2], f32)>,
    /// Seconds since the player died, or since the last bandit did.
    pub over_for: Option<(bool, f32)>,
}

const SWORD: [&str; 12] = [
    "..........##", ".........###", "........###.", ".......###..", "......###...", ".#...###....", ".##.###.....", "..####......", "...##.......", "..####......", ".##..#......", "##..........",
];
const DASH: [&str; 12] = [
    "............", "....##..##..", ".....##..##.", "###...##..##", "............", "......##..##", "####..##..##", "............", "###...##..##", ".....##..##.", "....##..##..", "............",
];
const SHIELD: [&str; 12] = [
    "....####....", ".##########.", ".#...##...#.", ".#...##...#.", ".#...##...#.", ".##########.", ".#...##...#.", ".#...##...#.", "..#..##..#..", "...#.##.#...", "....####....", ".....##.....",
];
const WHIRL: [&str; 12] = [
    "....#####...", "..##.....##.", ".#.........#", ".#..####...#", "#..#....#..#", "#..#..#.#..#", "#..#.##.#.#.", "#..#....#...", ".#..####....", "..#.......#.", "...##...##..", ".....###....",
];
const GALE: [&str; 12] = [
    "......###...", ".....#...#..", ".........#..", "#########...", "............", "##########..", "..........#.", "......#...#.", ".......###..", "######......", "......#.....", "....##......",
];

/// Where each ability stands in the bar, from the left: the mouse's two, then Q, E and R.
const PLACE: [f32; 5] = [0.0, 4.0, 1.0, 2.0, 3.0];
/// The abilities: name, key, picture, and whether it costs a spirit.
const SLOTS: [(&str, &str, &[&str], bool); 5] =
    [("strike", "LMB", &SWORD, false), ("dash", "R", &DASH, false), ("guard", "RMB", &SHIELD, false), ("whirl", "Q", &WHIRL, true), ("gale", "E", &GALE, true)];

/// The tips, in the order they are taught: the keys and what they do. Their places are `Settings::known`'s.
const TIPS: [(&[&str], &str); 6] = [
    (&["W", "A", "S", "D"], "Follow the path to the shrine"),
    (&["E"], "Gale: send wind at those ahead"),
    (&["LMB"], "Strike"),
    (&["Q"], "Whirl: cut everyone around you"),
    (&["RMB"], "Guard, as a bandit swings"),
    (&["R"], "Dash: slip through a blade"),
];
/// Seconds a tip is shown before it counts as read.
const TIP_SECS: f32 = 14.0;

const CONTROLS: [(&[&str], &str, &str, bool); 8] = [
    (&["W", "A", "S", "D"], "Run", "", false),
    (&["LMB"], "Strike", "Landing cuts earns spirit", false),
    (&["RMB"], "Guard", "As they swing: blocks and stuns", false),
    (&["Q"], "Whirl", "Cuts everyone around you", true),
    (&["E"], "Gale", "Wind that hits all ahead", true),
    (&["R", "Space"], "Dash", "Blades pass through you", false),
    (&["M"], "Sound on, off", "", false),
    (&["Esc"], "Pause", "", false),
];

pub struct Hud {
    pub screen: Screen,
    /// The screen the options or the controls were opened from.
    from: Screen,
    menu: Menu,
    pub settings: Settings,
    /// The sound is off (M); and a volume was just changed, so it should come on.
    pub muted: bool,
    pub unmute: bool,
    /// Sounds the menus ask for: the choice moved, something was taken.
    pub ticks: usize,
    pub takes: usize,
    /// The health the bar showed last frame: lost health drains away behind the bar.
    shown: f32,
    /// Seconds since the screen changed, and since the HUD began.
    age: f32,
    time: f32,
    /// For each ability: seconds since it was used and since it came ready; then since one was refused.
    used: [f32; 5],
    lit: [f32; 5],
    refused: f32,
    /// The tip on screen, how visible it is, and seconds since it was followed.
    tip: Option<usize>,
    tip_alpha: f32,
    followed: Option<f32>,
    /// Seconds each tip has been up.
    read: [f32; 6],
}

/// A browser page cannot be closed from inside, so there the menus have no Quit.
const CAN_QUIT: bool = !cfg!(target_arch = "wasm32");

fn menu(screen: Screen, s: &Settings) -> Menu {
    let quit = |mut items: Vec<&'static str>| {
        if CAN_QUIT {
            items.push("Quit");
        }
        items
    };
    let slider = |name: &str, v: f32| Item::Slider(name.to_string(), v);
    match screen {
        Screen::Title => Menu::list("THE FIELD", &quit(vec!["Play", "Controls", "Options"])),
        Screen::Paused => Menu::list("PAUSED", &quit(vec!["Resume", "Controls", "Options", "Start again"])),
        Screen::Won => Menu::list("THE FIELD IS QUIET", &quit(vec!["Play again", "Options"])),
        Screen::Lost => Menu::list("YOU FELL", &quit(vec!["Try again", "Controls", "Options"])),
        Screen::Options => Menu::new(
            "OPTIONS",
            vec![
                slider("Master volume", s.master),
                slider("Music", s.music),
                slider("Fight sounds", s.effects),
                slider("Wind and rain", s.weather),
                Item::Switch("Screen shake".to_string(), s.shake),
                Item::Switch("Tips".to_string(), s.tips),
                Item::Button("Back".to_string()),
            ],
        ),
        Screen::Controls | Screen::Playing => Menu::list("", &[]),
    }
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
            shown: 1.0,
            age: 0.0,
            time: 0.0,
            used: [9.0; 5],
            lit: [9.0; 5],
            refused: 9.0,
            tip: None,
            tip_alpha: 0.0,
            followed: None,
            read: [0.0; 6],
        }
    }

    /// The screen that says what the game behind is doing: for the options and the controls, the one they were
    /// opened from.
    pub fn base(&self) -> Screen {
        if matches!(self.screen, Screen::Options | Screen::Controls) { self.from } else { self.screen }
    }

    fn go(&mut self, screen: Screen) {
        if matches!(screen, Screen::Options | Screen::Controls) {
            self.from = self.base();
        }
        let left = std::mem::replace(&mut self.screen, screen);
        self.menu = menu(screen, &self.settings);
        self.age = 0.0;
        // back where one was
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

        // the end screens come up a moment after the last blow
        let was = self.screen;
        match self.screen {
            Screen::Playing => match now.over_for {
                Some((won, t)) if t > 1.4 => self.go(if won { Screen::Won } else { Screen::Lost }),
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
            self.abilities(ui, now, dt);
            self.tips(ui, now, dt);
            return Ask::Nothing;
        }

        // the field goes dark, darkest at the top and the bottom
        let dark = if self.base() == Screen::Title && self.screen == Screen::Title { 0.3 } else { 0.55 };
        ui.dim(dark);
        let (w, h) = (ui.size[0], ui.size[1]);
        ui.fade([0.0, 0.0, w, (h * 0.35).round()], [8, 8, 14, 255], 0.7, 0.0, true);
        ui.fade([0.0, h - (h * 0.35).round(), w, (h * 0.35).round()], [8, 8, 14, 255], 0.0, 0.8, true);
        // what brought this screen up does not work it too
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

    /// Takes over a changed line of the options.
    fn set(&mut self, n: usize) {
        let s = &mut self.settings;
        match (n, &self.menu.items[n]) {
            (0, Item::Slider(_, v)) => s.master = *v,
            (1, Item::Slider(_, v)) => s.music = *v,
            (2, Item::Slider(_, v)) => s.effects = *v,
            (3, Item::Slider(_, v)) => s.weather = *v,
            (4, Item::Switch(_, on)) => s.shake = *on,
            (5, Item::Switch(_, on)) => {
                s.tips = *on;
                // switched on, they start over
                s.known = [false; 6];
                self.read = [0.0; 6];
            }
            _ => {}
        }
        self.unmute |= n < 4;
        s.changed();
    }

    /// The keys that work a menu, along the bottom.
    fn foot(&self, ui: &mut Ui) {
        let y = ui.size[1] - 16.0;
        let set: &[(&[&str], &str)] = if self.screen == Screen::Options {
            &[(&["W", "S"], "choose"), (&["A", "D"], "change"), (&["Esc"], "back")]
        } else {
            &[(&["W", "S"], "choose"), (&["Enter"], "select")]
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
            let text = "The sound is off: M turns it on";
            ui.centred(y - 14.0, 1.0, GOLD, text);
        }
    }

    fn controls(&self, ui: &mut Ui) {
        let before = ui.alpha;
        ui.alpha = (self.age / 0.16).min(1.0);
        let pitch = 14.0f32.min(((ui.size[1] - 58.0) / CONTROLS.len() as f32).floor()).max(11.0);
        let top = ((ui.size[1] - 58.0 - pitch * CONTROLS.len() as f32) * 0.5).max(2.0).floor();
        heading(ui, top, 2.0, "CONTROLS");
        // as wide as the longest line; without the remarks where there is no room for them
        let (keys, names, notes) = (88.0, 84.0, 31.0 * ui::ADVANCE);
        let full = keys + names + notes <= ui.size[0] - 12.0;
        let w = keys + names + if full { notes } else { 0.0 };
        let left = ((ui.size[0] - w) * 0.5).floor();
        for (n, (caps, name, note, spirit)) in CONTROLS.iter().enumerate() {
            let y = top + 36.0 + n as f32 * pitch;
            let mut x = left + keys - 8.0 - caps.iter().map(|k| ui::key_width(k) + 1.0).sum::<f32>();
            for k in *caps {
                x += ui.key(x, y, k) + 1.0;
            }
            ui.label(left + keys, y + 2.0, 1.0, GOLD, name);
            if *spirit {
                // what it costs: a box like those under the health bar
                ui.bar(left + keys + 35.0, y + 3.0, 14.0, 5.0, 1.0, TEAL, INK);
            }
            if full {
                ui.label(left + keys + names, y + 2.0, 1.0, WHITE, note);
            }
        }
        ui.bar(((ui.size[0] - 218.0) * 0.5).floor(), ui.size[1] - 13.0, 14.0, 5.0, 1.0, TEAL, INK);
        ui.label(((ui.size[0] - 218.0) * 0.5).floor() + 19.0, ui.size[1] - 14.0, 1.0, DIM, "costs one spirit");
        let x = ((ui.size[0] + 218.0) * 0.5).floor() - 24.0 - ui::key_width("Esc");
        let cap = ui.key(x - 4.0, ui.size[1] - 16.0, "Esc");
        ui.label(x + cap, ui.size[1] - 14.0, 1.0, DIM, "back");
        ui.alpha = before;
    }

    /// Health, spirit and the bandits.
    fn state(&mut self, ui: &mut Ui, now: &Standing, dt: f32) {
        // bandits who are hurt show how much
        for (at, part) in &now.hurt {
            let p = ui.over(*at, 34.0);
            ui.bar(p[0] - 9.0, p[1], 18.0, 4.0, *part, RED, [52, 22, 24, 255]);
        }

        // near death the edges of the picture beat red
        if now.health > 0.0 && now.health < 0.3 && self.screen == Screen::Playing {
            let beat = 0.2 + 0.14 * (self.time * 6.0).sin();
            let (w, h) = (ui.size[0], ui.size[1]);
            for (area, from, to, down) in [([0.0, 0.0, 36.0, h], beat, 0.0, false), ([w - 36.0, 0.0, 36.0, h], 0.0, beat, false), ([0.0, 0.0, w, 24.0], beat, 0.0, true), ([0.0, h - 24.0, w, 24.0], 0.0, beat, true)] {
                ui.fade(area, [200, 30, 30, 255], from, to, down);
            }
        }

        // health, top left: what was just lost shows pale for a moment
        self.shown = if now.health >= self.shown { now.health } else { (self.shown - 0.7 * dt).max(now.health) };
        let (x, y, w) = (7.0, 7.0, 95.0);
        ui.rect(x - 2.0, y - 2.0, w + 4.0, 20.0, [12, 12, 18, 150]);
        ui.bar(x, y, w, 8.0, self.shown, [236, 214, 186, 255], [52, 22, 24, 255]);
        let filled = ((w - 2.0) * now.health.clamp(0.0, 1.0)).ceil();
        ui.rect(x + 1.0, y + 1.0, filled, 6.0, RED);
        ui.rect(x + 1.0, y + 1.0, filled, 1.0, [230, 110, 92, 255]);
        // spirit, under it: a box for each whole one, the next filling up; red when there is too little
        let short = self.refused < 0.35;
        for n in 0..SPIRIT as usize {
            let part = (now.spirit - n as f32).clamp(0.0, 1.0);
            let fill = if part >= 1.0 { TEAL } else { [70, 112, 122, 255] };
            ui.bar(x + n as f32 * 32.0, y + 10.0, 31.0, 6.0, part, fill, if short { [150, 40, 40, 255] } else { [22, 34, 44, 255] });
        }

        // bandits, top right: a mark for each, hollow once it is down
        let total = now.foes_at_start.max(now.foes);
        let right = ui.size[0] - 7.0;
        ui.rect(right - total as f32 * 7.0 - 2.0, y - 2.0, total as f32 * 7.0 + 3.0, 11.0, [12, 12, 18, 150]);
        for n in 0..total {
            let mx = right - (total - n) as f32 * 7.0;
            ui.rect(mx, y, 6.0, 7.0, INK);
            ui.rect(mx + 1.0, y + 1.0, 4.0, 5.0, if n < now.foes { GOLD } else { [44, 40, 40, 255] });
        }
        if self.muted {
            ui.label(right - ui::width("sound off (M)", 1.0), y + 12.0, 1.0, DIM, "sound off (M)");
        }
    }

    /// The ability bar, along the bottom.
    fn abilities(&mut self, ui: &mut Ui, now: &Standing, dt: f32) {
        const SIZE: f32 = 22.0;
        const PITCH: f32 = 40.0;
        self.refused = if now.refused { 0.0 } else { self.refused + dt };
        let left = ((ui.size[0] - PITCH * 4.0 - SIZE) * 0.5).floor();
        let top = ui.size[1] - SIZE - 16.0;
        ui.fade([0.0, top - 10.0, ui.size[0], ui.size[1] - top + 10.0], [8, 8, 14, 255], 0.0, 0.45, true);
        for (n, (name, key, icon, spirit)) in SLOTS.iter().enumerate() {
            let ready = now.ready[n].clamp(0.0, 1.0);
            self.used[n] = if now.used[n] { 0.0 } else { self.used[n] + dt };
            // counted from the moment it is ready again
            self.lit[n] = if ready < 1.0 { 0.0 } else { self.lit[n] + dt };
            let on = ready >= 1.0;
            let (x, accent) = (left + PLACE[n] * PITCH, if *spirit { TEAL } else { GOLD });
            let call = n == 2 && now.threat.is_some();

            ui.rect(x, top, SIZE, SIZE, [12, 12, 18, 220]);
            // what it has got back so far rises from the bottom
            let up = ((SIZE - 2.0) * ready).floor();
            ui.rect(x + 1.0, top + SIZE - 1.0 - up, SIZE - 2.0, up, if on { [50, 46, 46, 235] } else { [36, 40, 48, 235] });
            let edge: Colour = if call {
                WHITE
            } else if *spirit && self.refused < 0.35 && !on {
                RED
            } else if on {
                accent
            } else {
                [74, 72, 76, 255]
            };
            ui.frame(x, top, SIZE, SIZE, edge);
            let flash = (1.0 - self.used[n] / 0.2).max(if self.lit[n] > 0.0 { (1.0 - self.lit[n] / 0.25) * 0.6 } else { 0.0 }).clamp(0.0, 1.0);
            if flash > 0.0 || call {
                let much = if call { 0.35 + 0.25 * (self.time * 24.0).sin() } else { flash * 0.7 };
                ui.rect(x + 1.0, top + 1.0, SIZE - 2.0, SIZE - 2.0, [accent[0], accent[1], accent[2], (much * 255.0) as u8]);
            }
            ui.icon(x + 5.0, top + 5.0, if on { WHITE } else { [112, 110, 112, 255] }, icon);
            let cap = ui::key_width(key);
            ui.key((x + (SIZE - cap) * 0.5).floor(), top - 7.0, key);
            ui.label((x + (SIZE - ui::width(name, 1.0)) * 0.5).floor(), top + SIZE + 3.0, 1.0, if on { WHITE } else { DIM }, name);
        }
    }

    /// Shows the next ability the player has not used, when it would help.
    fn tips(&mut self, ui: &mut Ui, now: &Standing, dt: f32) {
        let s = &mut self.settings;
        if !s.tips || now.over_for.is_some() {
            return;
        }
        // the moment to guard: the key over the head of whoever is about to cut
        if let Some(at) = now.threat {
            let p = ui.over(at, 44.0);
            let hop = ((self.time * 18.0).sin() * 1.5).round();
            ui.key(p[0] - (ui::key_width("RMB") * 0.5).floor(), p[1] + hop, "RMB");
        }

        let mut learn = |n: usize| {
            if !s.known[n] {
                s.known[n] = true;
                s.changed();
                true
            } else {
                false
            }
        };
        for (n, done) in [now.running && self.time > 1.5, now.used[4], now.landed, now.used[3], now.turned, now.used[1]].into_iter().enumerate() {
            if done && learn(n) && self.tip == Some(n) {
                self.followed = Some(0.0);
            }
        }
        if let Some(n) = self.tip {
            self.read[n] += dt;
            if self.read[n] > TIP_SECS && learn(n) {
                self.followed = Some(1.0);
            }
        }

        let able = now.spirit >= 1.0;
        let helps = [true, able && now.near > 45.0 && now.near < 170.0, now.near < 70.0, able && now.crowd >= 1, now.near < 70.0, now.near < 70.0];
        let known = self.settings.known;
        if let Some(t) = &mut self.followed {
            *t += dt;
        }
        // a tip stays until it was followed or no longer fits, then fades before the next
        let stay = self.tip.is_some_and(|n| if known[n] { self.followed.is_some_and(|t| t < 0.7) } else { helps[n] });
        self.tip_alpha = (self.tip_alpha + if stay { dt * 6.0 } else { -dt * 4.0 }).clamp(0.0, 1.0);
        if !stay && self.tip_alpha <= 0.0 {
            self.followed = None;
            self.tip = (0..TIPS.len()).find(|&n| !known[n] && helps[n]);
        }
        let Some(n) = self.tip else { return };

        let (keys, text) = TIPS[n];
        let caps = keys.iter().map(|k| ui::key_width(k) + 1.0).sum::<f32>();
        let w = caps + 5.0 + ui::width(text, 1.0) + 14.0;
        let (x, y) = (((ui.size[0] - w) * 0.5).floor(), ui.size[1] - 70.0);
        let before = ui.alpha;
        ui.alpha = self.tip_alpha;
        ui.rect(x, y, w, 17.0, [12, 12, 18, 225]);
        let done = self.followed.is_some_and(|t| t < 0.7);
        ui.frame(x, y, w, 17.0, if done { TEAL } else { [150, 122, 66, 255] });
        let mut at = x + 7.0;
        for k in keys {
            at += ui.key(at, y + 3.0, k) + 1.0;
        }
        ui.text(at + 4.0, y + 5.0, 1.0, if done { TEAL } else { WHITE }, text);
        ui.alpha = before;
    }
}
