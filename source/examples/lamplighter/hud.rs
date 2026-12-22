//! What is drawn over the picture: lanterns lit, the dusk that is left, the key to press, and the screens.

use crate::game::{End, Game, LIMIT};
use susuki::app::Ask;
use susuki::ui::{self, Did, Menu, Ui, UiInput, DIM, GOLD, INK, RED, WHITE};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Title,
    Playing,
    Paused,
    Won,
    Lost,
}

/// Seconds between the end and its screen: time to look at the last lantern, or at the dark.
pub const AFTER: f32 = 2.2;
const LAMP: [&str; 9] = ["...#...", ".#####.", "#######", ".#...#.", ".#...#.", ".#...#.", ".#####.", "..###..", ".#####."];
const FLAME: [&str; 3] = ["###", "###", "###"];

pub struct Hud {
    pub screen: Screen,
    menu: Menu,
    time: f32,
}

fn menu(screen: Screen) -> Menu {
    match screen {
        Screen::Title => Menu::list("LAMPLIGHTER", &["Begin", "Quit"]),
        Screen::Playing => Menu::list("", &[]),
        Screen::Paused => Menu::list("PAUSED", &["Resume", "Start again", "Quit"]),
        Screen::Won => Menu::list("THE MEADOW IS LIT", &["Walk again", "Quit"]),
        Screen::Lost => Menu::list("NIGHT HAS FALLEN", &["Try again", "Quit"]),
    }
}

impl Hud {
    pub fn new(screen: Screen) -> Hud {
        Hud { screen, menu: menu(screen), time: 0.0 }
    }

    fn go(&mut self, screen: Screen) {
        self.screen = screen;
        self.menu = menu(screen);
    }

    pub fn draw(&mut self, ui: &mut Ui, input: &UiInput, game: &Game) -> Ask {
        self.time += input.dt;
        let was = self.screen;
        match (self.screen, game.end) {
            (Screen::Playing, Some(end)) if game.over > AFTER => self.go(if end == End::Won { Screen::Won } else { Screen::Lost }),
            (Screen::Playing, None) if input.back => self.go(Screen::Paused),
            (Screen::Paused, _) if input.back => self.go(Screen::Playing),
            _ => {}
        }
        if self.screen == Screen::Playing {
            self.state(ui, game);
            return Ask::Nothing;
        }

        // the won screen stays light enough to see the lanterns behind it
        let (w, h) = (ui.size[0], ui.size[1]);
        ui.dim(match self.screen {
            Screen::Won => 0.1,
            Screen::Title => 0.3,
            _ => 0.5,
        });
        ui.fade([0.0, 0.0, w, (h * 0.35).round()], [8, 8, 14, 255], 0.6, 0.0, true);
        ui.fade([0.0, h - (h * 0.35).round(), w, (h * 0.35).round()], [8, 8, 14, 255], 0.0, if self.screen == Screen::Won { 0.3 } else { 0.7 }, true);
        // the key that brought this screen up does not work it too
        let input = if was == self.screen { *input } else { UiInput { dt: input.dt, ..UiInput::default() } };
        let did = self.menu.step(&input, ui.size);
        self.menu.draw(ui);
        let line = match self.screen {
            Screen::Title => "Light the eight stone lanterns before night falls.".to_string(),
            Screen::Won => format!("All {} lanterns burn, with {} of dusk to spare.", game.lanterns.len(), clock(game.left())),
            Screen::Lost => format!("{} of {} lanterns were lit.", game.lit(), game.lanterns.len()),
            _ => String::new(),
        };
        ui.centred((h * 0.64).round(), 1.0, WHITE, &line);
        if matches!(self.screen, Screen::Title | Screen::Paused) {
            self.keys(ui, h - 34.0);
        }
        match did {
            Some(Did::Took(n)) => match self.menu.name(n) {
                "Quit" => Ask::Quit,
                "Begin" | "Resume" => {
                    self.go(Screen::Playing);
                    Ask::Nothing
                }
                _ => Ask::Restart,
            },
            _ => Ask::Nothing,
        }
    }

    /// The keys, in the middle of the picture's width.
    fn keys(&self, ui: &mut Ui, y: f32) {
        let set: [(&[&str], &str); 3] = [(&["W", "A", "S", "D"], "walk"), (&["E"], "light a lantern"), (&["Esc"], "pause")];
        let wide = |p: &(&[&str], &str)| p.0.iter().map(|k| ui::key_width(k) + 1.0).sum::<f32>() + 3.0 + ui::width(p.1, 1.0);
        let mut x = ((ui.size[0] - set.iter().map(wide).sum::<f32>() - 28.0) * 0.5).floor();
        for part in &set {
            let end = x + wide(part);
            for k in part.0 {
                x += ui.key(x, y, k) + 1.0;
            }
            ui.label(x + 3.0, y + 2.0, 1.0, DIM, part.1);
            x = end + 14.0;
        }
    }

    fn state(&mut self, ui: &mut Ui, game: &Game) {
        // a lantern for each, with a flame in as many as burn
        let n = game.lanterns.len();
        ui.rect(5.0, 5.0, n as f32 * 10.0 + 3.0, 13.0, [12, 12, 18, 150]);
        for i in 0..n {
            let (x, on) = (7.0 + i as f32 * 10.0, i < game.lit());
            ui.icon(x, 7.0, if on { WHITE } else { [112, 110, 116, 255] }, &LAMP);
            if on {
                ui.icon(x + 2.0, 10.0, GOLD, &FLAME);
            }
        }
        // the dusk that is left
        let (left, w) = (game.left(), 90.0);
        let (text, x) = (clock(left), ui.size[0] - w - 7.0);
        let late = left < 20.0 && game.end.is_none();
        let wide = ui::width(&text, 1.0);
        ui.rect(x - 6.0 - wide, 5.0, w + 8.0 + wide, 13.0, [12, 12, 18, 150]);
        ui.bar(x, 8.0, w - 1.0, 7.0, left / LIMIT, if late { RED } else { GOLD }, [36, 36, 58, 255]);
        ui.label(x - 4.0 - wide, 8.0, 1.0, if late && (self.time * 2.0).fract() < 0.5 { RED } else { WHITE }, &text);
        if game.end.is_some() {
            return;
        }

        if let Some(n) = game.at_hand() {
            let p = ui.over(game.lanterns[n].pos, 50.0);
            let x = p[0] - ((ui::key_width("E") + 3.0 + ui::width("light", 1.0)) * 0.5).floor();
            let cap = ui.key(x, p[1], "E");
            ui.label(x + cap + 3.0, p[1] + 2.0, 1.0, WHITE, "light");
        } else if let Some(n) = game.nearest() {
            // a small mark at the picture's edge shows the way to the nearest unlit lantern when it is out of sight
            let (p, m) = (ui.over(game.lanterns[n].pos, 12.0), 14.0);
            let at = [p[0].clamp(m, ui.size[0] - m), p[1].clamp(m + 12.0, ui.size[1] - m)];
            if at != p {
                for (d, colour) in [(1.0, INK), (0.0, GOLD)] {
                    ui.icon(at[0] - 2.0 + d, at[1] - 2.0 + d, colour, &["..#..", ".###.", "#####", ".###.", "..#.."]);
                }
            }
        }
        if game.clock < 7.0 {
            self.keys(ui, ui.size[1] - 22.0);
        }
    }
}

fn clock(secs: f32) -> String {
    let s = secs.ceil() as u32;
    format!("{}:{:02}", s / 60, s % 60)
}
