//! Flat sprites: characters and effects drawn as upright pictures instead of stacks of slices.
//!
//! `load` reads `<dir>/sprites.json` and the sheets it names and packs the sheets into one atlas
//! (kept apart from the slice atlas: these pixels have real alpha). A sheet is a grid of equal cells; an animation
//! is `dirs` rows of `frames` cells. `write_placeholders` draws stand-in sheets in code, so the engine can be
//! tried before there is any art.

use crate::assets::read_png;
use serde::Deserialize;
use std::{collections::BTreeMap, f32::consts::PI, path::Path};

/// The atlas is never wider than this.
const MAX_ATLAS_W: u32 = 4096;

#[derive(Deserialize)]
struct SpritesJson {
    /// Optional: ids of an earlier folder's sheets that this folder's sheets of the same id take the place of.
    #[serde(default)]
    replace: Vec<String>,
    sheets: Vec<SheetJson>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SheetJson {
    id: String,
    file: String,
    frame_w: u32,
    frame_h: u32,
    pivot: [f32; 2],
    #[serde(default)]
    height: f32,
    #[serde(default)]
    additive: bool,
    #[serde(default)]
    glow: bool,
    /// Optional, not part of the art contract: radius in px of the blob shadow (0 for none).
    shadow: Option<f32>,
    anims: BTreeMap<String, AnimJson>,
}

#[derive(Deserialize)]
struct AnimJson {
    row: u32,
    #[serde(default = "one")]
    dirs: u32,
    frames: u32,
    #[serde(default = "ten")]
    fps: f32,
    #[serde(default, rename = "loop")]
    looped: bool,
}

fn one() -> u32 {
    1
}
fn ten() -> f32 {
    10.0
}

pub struct Anim {
    pub name: String,
    pub row: u32,
    /// Rows this animation has, one per direction it was drawn from (1 = the same picture from every side).
    pub dirs: u32,
    pub frames: u32,
    pub fps: f32,
    pub looped: bool,
}

impl Anim {
    /// Seconds one play-through takes.
    pub fn secs(&self) -> f32 {
        self.frames as f32 / self.fps.max(1e-3)
    }
}

pub struct SpriteSheet {
    pub id: String,
    /// Width and height of one cell.
    pub frame: [u32; 2],
    /// The pixel of a cell that stands on the ground point.
    pub pivot: [f32; 2],
    /// Px the sprite stands tall: the height the lighting sees.
    pub height: f32,
    pub additive: bool,
    pub glow: bool,
    /// Radius in px of the blob shadow on the ground, 0 for none.
    pub shadow: f32,
    /// Sorted by name.
    pub anims: Vec<Anim>,
    /// Where the sheet's top-left corner is in the atlas.
    pub at: [u32; 2],
}

impl SpriteSheet {
    pub fn anim(&self, name: &str) -> Option<usize> {
        self.anims.iter().position(|a| a.name == name)
    }

    /// Drawn in the blended effects pass rather than as a solid, lit, shadow-casting picture.
    pub fn is_effect(&self) -> bool {
        self.additive || self.glow
    }

    /// The row offset for a sprite turned `turn` radians on screen (0 faces the viewer, as for objects).
    pub fn dir(&self, anim: usize, turn: f32) -> u32 {
        let dirs = self.anims[anim].dirs.max(1);
        (turn / (2.0 * PI) * dirs as f32).round().rem_euclid(dirs as f32) as u32 % dirs
    }

    /// The frame showing `time` seconds into the animation: it wraps when the animation loops and otherwise
    /// stays on the last frame.
    pub fn frame_at(&self, anim: usize, time: f32) -> u32 {
        let a = &self.anims[anim];
        let n = (time.max(0.0) * a.fps + 1e-4).floor() as u32;
        if a.looped {
            n % a.frames
        } else {
            n.min(a.frames - 1)
        }
    }

    /// Atlas rectangle (x, y, w, h) of one cell.
    pub fn cell(&self, anim: usize, dir: u32, frame: u32) -> [u16; 4] {
        let a = &self.anims[anim];
        [
            (self.at[0] + frame.min(a.frames - 1) * self.frame[0]) as u16,
            (self.at[1] + (a.row + dir.min(a.dirs - 1)) * self.frame[1]) as u16,
            self.frame[0] as u16,
            self.frame[1] as u16,
        ]
    }
}

/// Every sprite sheet and the atlas they are packed in (RGBA, straight alpha).
pub struct SpriteSet {
    pub sheets: Vec<SpriteSheet>,
    pub atlas: Vec<u8>,
    pub atlas_w: u32,
    pub atlas_h: u32,
}

impl SpriteSet {
    /// No sprites at all: what the engine runs with when there is no sprites folder.
    pub fn empty() -> SpriteSet {
        SpriteSet { sheets: Vec::new(), atlas: vec![0; 4], atlas_w: 1, atlas_h: 1 }
    }

    pub fn sheet(&self, id: &str) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == id)
    }
}

/// Loads `<dir>/sprites.json`. A sheet's `file` is looked for beside `dir` first (the contract writes
/// `"sprites/x.png"`, relative to the assets folder), then inside `dir` by its bare name.
pub fn load(dir: &Path) -> Result<SpriteSet, String> {
    load_packs(&[dir])
}

/// Loads the sheets of several sprite folders as one set: those of the first, then those of the second, and so on,
/// so a sheet of an earlier folder keeps its index. A sheet id that is in two folders is an error unless the later
/// folder's sprites.json names it in `"replace": ["id"]`: then its sheet takes the earlier one's place, at the same
/// index. No folder at all gives `SpriteSet::empty`.
pub fn load_packs(dirs: &[&Path]) -> Result<SpriteSet, String> {
    if dirs.is_empty() {
        return Ok(SpriteSet::empty());
    }
    // every sheet with its picture and the folder it came from
    let mut all: Vec<(SheetJson, (Vec<u8>, u32, u32), usize)> = Vec::new();
    for (n, dir) in dirs.iter().enumerate() {
        let path = dir.join("sprites.json");
        let text = crate::files::read_text(&path)?;
        let json: SpritesJson = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let before = all.len();
        for s in json.sheets {
            let beside = dir.parent().unwrap_or(Path::new("")).join(&s.file);
            let inside = dir.join(Path::new(&s.file).file_name().unwrap_or_default());
            let (px, w, h) = read_png(if crate::files::is_file(&beside) { &beside } else { &inside })?;
            let bad = |why: String| Err(format!("sprite sheet {}: {why}", s.id));
            if s.frame_w == 0 || s.frame_h == 0 || s.frame_w > 1024 || s.frame_h > 1024 {
                return bad(format!("cells of {} x {} px", s.frame_w, s.frame_h));
            }
            if w > MAX_ATLAS_W || h > 16384 {
                return bad(format!("{w} x {h} px is too big"));
            }
            if s.anims.is_empty() {
                return bad("no anims".to_string());
            }
            for (name, a) in &s.anims {
                if a.frames == 0 || a.dirs == 0 || !(a.fps > 0.0) {
                    return bad(format!("anim {name} needs frames, dirs and fps above 0"));
                }
                if a.frames * s.frame_w > w || (a.row + a.dirs) * s.frame_h > h {
                    return bad(format!("anim {name} needs {} x {} px, the picture is {w} x {h}", a.frames * s.frame_w, (a.row + a.dirs) * s.frame_h));
                }
            }
            match all[..before].iter().position(|e| e.0.id == s.id) {
                Some(old) if json.replace.contains(&s.id) => all[old] = (s, (px, w, h), n),
                Some(old) => {
                    return bad(format!(
                        "it is in both {} and {}: an id may be in one folder only. Give the later one a new id, or name it in \"replace\" in the later sprites.json if it is meant to be drawn instead of the first",
                        dirs[all[old].2].display(),
                        dir.display()
                    ))
                }
                None => all.push((s, (px, w, h), n)),
            }
        }
    }
    // as wide as all the sheets side by side, but never wider than the atlas may get: then they stack up
    let total: u32 = all.iter().map(|s| s.1 .1).sum();
    let atlas_w = total.clamp(1, MAX_ATLAS_W);
    let (places, used) = crate::assets::pack(&all.iter().map(|s| [s.1 .1, s.1 .2]).collect::<Vec<_>>(), atlas_w)?;
    let atlas_h = used.max(1);
    let mut atlas = vec![0u8; (atlas_w * atlas_h * 4) as usize];
    for ((_, (px, w, h), _), at) in all.iter().zip(&places) {
        for line in 0..*h {
            let from = (line * w * 4) as usize;
            let to = (((at[1] + line) * atlas_w + at[0]) * 4) as usize;
            atlas[to..to + (*w * 4) as usize].copy_from_slice(&px[from..from + (*w * 4) as usize]);
        }
    }
    let sheets = all
        .into_iter()
        .zip(places)
        .map(|((s, _, _), at)| {
            let effect = s.additive || s.glow;
            SpriteSheet {
                shadow: s.shadow.unwrap_or(if effect { 0.0 } else { (s.height * 0.27).max(3.0) }).clamp(0.0, 64.0),
                id: s.id,
                frame: [s.frame_w, s.frame_h],
                pivot: s.pivot,
                height: s.height.clamp(0.0, 1000.0),
                additive: s.additive,
                glow: s.glow,
                anims: s
                    .anims
                    .into_iter()
                    .map(|(name, a)| Anim { name, row: a.row, dirs: a.dirs, frames: a.frames, fps: a.fps, looped: a.looped })
                    .collect(),
                at,
            }
        })
        .collect();
    Ok(SpriteSet { sheets, atlas, atlas_w, atlas_h })
}

// ---------------------------------------------------------------------------------------------------------------
// Stand-in sheets, drawn here so the sprite test runs before the art exists. They follow the art contract.

struct Canvas {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32) -> Canvas {
        Canvas { w, h, px: vec![0; (w * h * 4) as usize] }
    }
    fn set(&mut self, x: i32, y: i32, c: [u8; 4]) {
        if x >= 0 && y >= 0 && (x as u32) < self.w && (y as u32) < self.h {
            let i = ((y as u32 * self.w + x as u32) * 4) as usize;
            self.px[i..i + 4].copy_from_slice(&c);
        }
    }
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: [u8; 4]) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.set(x, y, c);
            }
        }
    }
    fn disc(&mut self, cx: f32, cy: f32, r: f32, c: [u8; 4]) {
        for y in (cy - r).floor() as i32..=(cy + r).ceil() as i32 {
            for x in (cx - r).floor() as i32..=(cx + r).ceil() as i32 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                if dx * dx + dy * dy <= r * r {
                    self.set(x, y, c);
                }
            }
        }
    }
    fn line(&mut self, a: [f32; 2], b: [f32; 2], c: [u8; 4]) {
        let n = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().max(1.0) as i32;
        for i in 0..=n {
            let t = i as f32 / n as f32;
            self.set((a[0] + (b[0] - a[0]) * t).floor() as i32, (a[1] + (b[1] - a[1]) * t).floor() as i32, c);
        }
    }
}

/// One cell of a stand-in character: a body, a head with eyes on the side it faces, and a sword held out the way
/// it faces, so a picture shows at a glance which row was chosen.
fn draw_character(c: &mut Canvas, ox: i32, oy: i32, body: [u8; 3], anim: &str, dir: u32, frame: u32, frames: u32) {
    let a = dir as f32 * PI / 4.0;
    // the way it faces on screen: direction 0 is down the screen, then clockwise seen from above
    let (fx, fy) = (-a.sin(), a.cos());
    let f = frame as f32 / frames.max(1) as f32;
    let step = frame % 2 == 1;
    let (mut bob, mut lean, mut sword_turn) = (0, 0.0, 0.5);
    let mut tone = body;
    match anim {
        "idle" => bob = (frame / 2 % 2) as i32,
        "run" => bob = step as i32,
        "slash" => sword_turn = -1.4 + 2.8 * f,
        "dash" => lean = 3.0,
        "hurt" => {
            lean = -2.0;
            tone = [255, 235, 235];
        }
        // falls over: sinks a little further each frame
        "die" => bob = 3 * frame as i32,
        _ => {}
    }
    let solid = |c: [u8; 3]| [c[0], c[1], c[2], 255];
    let dark = |c: [u8; 3]| [(c[0] as f32 * 0.6) as u8, (c[1] as f32 * 0.6) as u8, (c[2] as f32 * 0.6) as u8, 255];
    let (x, y) = (ox + 24 + (fx * lean) as i32, oy + bob + (fy * lean * 0.5) as i32);
    let sword = |c: &mut Canvas| {
        let b = a + sword_turn;
        let hand = [x as f32 + fx * 5.0, y as f32 + 27.0];
        let tip = [hand[0] - b.sin() * 13.0, hand[1] + b.cos() * 13.0 * 0.75];
        c.line(hand, tip, [232, 238, 246, 255]);
        c.line([hand[0] + 1.0, hand[1]], [tip[0] + 1.0, tip[1]], [150, 160, 178, 255]);
    };
    if fy < 0.0 {
        sword(c);
    }
    // legs: in a run one foot is up on every other frame
    let lift = |up: bool| if anim == "run" && up { 2 } else { 0 };
    if anim != "die" || frame < 2 {
        c.rect(x - 4, y + 33, x - 1, oy + 40 - lift(step), dark(tone));
        c.rect(x + 1, y + 33, x + 4, oy + 40 - lift(!step), dark(tone));
    }
    c.rect(x - 5, y + 20, x + 5, (y + 34).min(oy + 40), solid(tone));
    c.rect(x - 5, y + 20, x - 3, (y + 34).min(oy + 40), dark(tone));
    c.disc(x as f32, y as f32 + 15.0, 5.0, [226, 184, 150, 255]);
    // hair over the back of the head, eyes on the front
    if fy < 0.5 {
        c.disc(x as f32 - fx * 2.0, y as f32 + 14.0 - fy, 4.2, [58, 44, 40, 255]);
    }
    if fy > -0.5 {
        let e = x as f32 + fx * 3.0;
        c.set((e - 1.5).floor() as i32, y + 15, [20, 20, 28, 255]);
        c.set((e + 1.5).floor() as i32, y + 15, [20, 20, 28, 255]);
    }
    if fy >= 0.0 {
        sword(c);
    }
}

fn draw_effect(c: &mut Canvas, id: &str, ox: i32, size: i32, frame: u32, frames: u32) {
    let f = frame as f32 / frames as f32;
    let mid = ox as f32 + size as f32 * 0.5;
    let half = size as f32 * 0.5;
    match id {
        // a blade of light sweeping round the front of somebody who faces down the screen (as the art contract
        // has it), bright at its leading end
        "slash" => {
            for y in 0..size {
                for x in 0..size {
                    let (dx, dy) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
                    let (r, ang) = ((dx * dx + dy * dy).sqrt(), dy.atan2(dx));
                    let head = -0.48 + 3.6 * f;
                    let behind = (head - ang).rem_euclid(2.0 * PI);
                    let thick = 3.2 * (1.0 - behind / 1.9);
                    if behind < 1.9 && (r - half * 0.75).abs() < thick {
                        let v = (255.0 * (1.0 - behind / 1.9) * (1.0 - f * 0.5)) as u8;
                        c.set(ox + x, y, [200, 240, 255, v.max(30)]);
                    }
                }
            }
        }
        "spark" => {
            let r = (frames - frame) as f32 * 0.9;
            c.disc(mid, half, r, [255, 170, 60, 255]);
            c.disc(mid, half, r * 0.55, [255, 244, 190, 255]);
        }
        "dust" => c.disc(mid, half, 2.0 + 5.0 * f, [176, 166, 148, (200.0 * (1.0 - f)) as u8 + 30]),
        // a tumbling petal: a short bar seen from four sides
        "petal" => {
            let b = frame as f32 * PI / 4.0;
            let (dx, dy) = (b.cos() * 2.5, b.sin() * 2.5);
            c.line([mid - dx, half - dy], [mid + dx, half + dy], [255, 170, 196, 255]);
            c.set(mid as i32, half as i32, [255, 214, 226, 255]);
        }
        "blood" => c.disc(mid, half, 2.6 - 1.4 * f, [170, 18, 28, 255]),
        // an impact flash: a white core and eight rays that run outward and thin
        _ => {
            for k in 0..8 {
                let b = k as f32 * PI / 4.0;
                let (r0, r1) = (half * 0.9 * f, half * (0.45 + 0.5 * f));
                c.line([mid + b.cos() * r0, half + b.sin() * r0], [mid + b.cos() * r1, half + b.sin() * r1], [255, 226, 130, 255]);
            }
            c.disc(mid, half, half * 0.45 * (1.0 - f), [255, 255, 255, 255]);
        }
    }
}

/// Writes stand-in sheets and their `sprites.json` into `dir` (the engine uses `out/sprites`, never `assets`).
pub fn write_placeholders(dir: &Path) -> Result<(), String> {
    let mut sheets = Vec::new();
    let folder = dir.file_name().and_then(|n| n.to_str()).unwrap_or("sprites").to_string();
    let characters: [(&str, [u8; 3], &[(&str, u32, f32, bool)]); 2] = [
        ("swordsman", [58, 110, 200], &[("idle", 4, 6.0, true), ("run", 6, 10.0, true), ("slash", 5, 14.0, false), ("dash", 3, 12.0, false), ("hurt", 2, 8.0, false)]),
        ("bandit", [176, 62, 52], &[("idle", 4, 6.0, true), ("run", 6, 10.0, true), ("slash", 5, 14.0, false), ("hurt", 2, 8.0, false), ("die", 5, 8.0, false)]),
    ];
    for (id, body, anims) in characters {
        let mut c = Canvas::new(48 * 6, 48 * 8 * anims.len() as u32);
        let mut list = serde_json::Map::new();
        for (n, &(name, frames, fps, looped)) in anims.iter().enumerate() {
            for dir in 0..8 {
                for frame in 0..frames {
                    draw_character(&mut c, frame as i32 * 48, (n as i32 * 8 + dir as i32) * 48, body, name, dir, frame, frames);
                }
            }
            list.insert(name.to_string(), serde_json::json!({ "row": n * 8, "dirs": 8, "frames": frames, "fps": fps, "loop": looped }));
        }
        crate::render::write_png(&dir.join(format!("{id}.png")), &c.px, c.w, c.h)?;
        sheets.push(serde_json::json!({
            "id": id, "file": format!("{folder}/{id}.png"), "frameW": 48, "frameH": 48, "pivot": [24, 40], "height": 30,
            "additive": false, "glow": false, "anims": list,
        }));
    }
    // id, cell size, frames, fps, loops, additive and glowing
    let effects: [(&str, u32, u32, f32, bool, bool); 6] = [
        ("slash", 32, 6, 20.0, false, true),
        ("spark", 8, 4, 12.0, false, true),
        ("dust", 16, 5, 10.0, false, false),
        ("petal", 8, 4, 8.0, true, false),
        ("blood", 8, 3, 8.0, false, false),
        ("hit", 24, 4, 16.0, false, true),
    ];
    for (id, size, frames, fps, looped, bright) in effects {
        let mut c = Canvas::new(size * frames, size);
        for frame in 0..frames {
            draw_effect(&mut c, id, (frame * size) as i32, size as i32, frame, frames);
        }
        crate::render::write_png(&dir.join(format!("{id}.png")), &c.px, c.w, c.h)?;
        sheets.push(serde_json::json!({
            "id": id, "file": format!("{folder}/{id}.png"), "frameW": size, "frameH": size, "pivot": [size / 2, size / 2], "height": 0,
            "additive": bright, "glow": bright,
            "anims": { "play": { "row": 0, "dirs": 1, "frames": frames, "fps": fps, "loop": looped } },
        }));
    }
    let text = serde_json::to_string_pretty(&serde_json::json!({ "sheets": sheets })).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("sprites.json"), text).map_err(|e| format!("{}: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of stand-in sheets, with `change` applied to its sprites.json.
    fn folder(name: &str, change: impl Fn(&mut serde_json::Value)) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("susuki-sprites-{}-{name}", std::process::id())).join("sprites");
        std::fs::create_dir_all(&dir).unwrap();
        write_placeholders(&dir).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("sprites.json")).unwrap()).unwrap();
        change(&mut json);
        std::fs::write(dir.join("sprites.json"), json.to_string()).unwrap();
        dir
    }

    /// The pixels of a sheet's first cell.
    fn cell(set: &SpriteSet, sheet: usize) -> Vec<u8> {
        let [x, y, w, h] = set.sheets[sheet].cell(0, 0, 0).map(|v| v as u32);
        (y..y + h).flat_map(|line| set.atlas[((line * set.atlas_w + x) * 4) as usize..((line * set.atlas_w + x + w) * 4) as usize].to_vec()).collect()
    }

    #[test]
    fn sprite_folders_load_as_one_set() {
        let first = folder("first", |_| {});
        // a second folder with sheets of its own: the same pictures under other ids
        let more = folder("more", |json| {
            for s in json["sheets"].as_array_mut().unwrap() {
                s["id"] = format!("{}-b", s["id"].as_str().unwrap()).into();
            }
        });
        let alone = load(&first).unwrap();
        let both = load_packs(&[&first, &more]).unwrap();
        assert_eq!(both.sheets.len(), alone.sheets.len() * 2);
        for (n, s) in alone.sheets.iter().enumerate() {
            assert_eq!(both.sheet(&s.id), Some(n), "{} keeps its place", s.id);
            assert_eq!(both.sheet(&format!("{}-b", s.id)), Some(alone.sheets.len() + n));
            assert!(cell(&both, n) == cell(&alone, n) && cell(&both, alone.sheets.len() + n) == cell(&alone, n));
        }
        // no two sheets share a pixel of the atlas
        let mut taken = vec![false; (both.atlas_w * both.atlas_h) as usize];
        for s in &both.sheets {
            let rows = s.anims.iter().map(|a| a.row + a.dirs).max().unwrap();
            let cols = s.anims.iter().map(|a| a.frames).max().unwrap();
            for y in s.at[1]..s.at[1] + rows * s.frame[1] {
                for x in s.at[0]..s.at[0] + cols * s.frame[0] {
                    assert!(!std::mem::replace(&mut taken[(y * both.atlas_w + x) as usize], true), "{}: pixel {x},{y} is taken", s.id);
                }
            }
        }
        // the same ids twice is an error, unless the later folder says it replaces them
        let e = load_packs(&[&first, &first]).err().unwrap();
        assert!(e.contains("it is in both") && e.contains("\"replace\""), "{e}");
        let skin = folder("skin", |json| {
            json["replace"] = serde_json::json!(["dust"]);
            let sheets = json["sheets"].as_array_mut().unwrap();
            sheets.retain(|s| s["id"] == "dust");
            // drawn from another picture, to tell them apart
            sheets[0]["file"] = "sprites/blood.png".into();
            sheets[0]["frameW"] = 8.into();
            sheets[0]["frameH"] = 8.into();
            sheets[0]["anims"]["play"]["frames"] = 3.into();
        });
        let skinned = load_packs(&[&first, &skin]).unwrap();
        assert_eq!(skinned.sheets.len(), alone.sheets.len());
        let (dust, blood) = (alone.sheet("dust").unwrap(), alone.sheet("blood").unwrap());
        assert_eq!(skinned.sheet("dust"), Some(dust));
        assert!(cell(&skinned, dust) == cell(&alone, blood) && skinned.sheets[dust].frame == [8, 8]);
        assert!(load_packs(&[]).unwrap().sheets.is_empty());
        for dir in [first, more, skin] {
            std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
        }
    }
}
