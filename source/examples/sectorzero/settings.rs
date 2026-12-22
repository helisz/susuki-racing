//! What the player has set in the options. Kept between games: a file on the desktop, the browser's storage on a
//! page.

use serde::{Deserialize, Serialize};
use susuki::save::SaveStore;

const SCHEMA: u32 = 1;
/// Seconds after the last change until it is written: a slider on the move is not written at every step.
const SETTLE: f32 = 0.5;
/// Where the sliders stand at first. There they are as loud as they were mixed; from there they go up as well as down.
const MIXED: f32 = 0.7;

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub master: f32,
    pub effects: f32,
    pub shake: bool,
    /// Seconds until a change is written.
    #[serde(skip)]
    due: Option<f32>,
    #[serde(skip)]
    store: Option<SaveStore>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { master: 1.0, effects: MIXED, shake: true, due: None, store: None }
    }
}

impl Settings {
    /// The player's own, or the first ones if there are none or they cannot be read.
    pub fn load() -> Settings {
        let Ok(store) = SaveStore::new("susuki-sectorzero") else { return Settings::default() };
        let mut s = match store.load::<Settings>(SCHEMA) {
            Ok(Some(found)) => found.data,
            Ok(None) => Settings::default(),
            Err(e) => {
                eprintln!("the settings could not be read: {e}");
                Settings::default()
            }
        };
        for v in [&mut s.master, &mut s.effects] {
            *v = v.clamp(0.0, 1.0);
        }
        s.store = Some(store);
        s
    }

    pub fn changed(&mut self) {
        self.due = Some(SETTLE);
    }

    pub fn tick(&mut self, dt: f32) {
        if let Some(due) = &mut self.due {
            *due -= dt;
            if *due <= 0.0 {
                self.flush();
            }
        }
    }

    /// Writes a change that has not been written yet.
    pub fn flush(&mut self) {
        if self.due.take().is_none() {
            return;
        }
        if let Some(Err(e)) = self.store.as_ref().map(|store| store.save(self, SCHEMA)) {
            eprintln!("the settings could not be saved: {e}");
        }
    }

    /// How much louder or quieter than it was mixed a slider makes its sound. Squared, since that is nearer to how
    /// loud it seems.
    pub fn gain(v: f32) -> f32 {
        (v / MIXED).powi(2)
    }
}
