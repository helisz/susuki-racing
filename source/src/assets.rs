//! Loads what `tools/export.js` writes: `objects.json` and the slice sheets, and packs every slice into one atlas.
//!
//! A sheet is one row of equal slices, ground slice on the left. Most of a slice is empty, so each slice is trimmed
//! to the rectangle its pixels cover and only that rectangle goes into the atlas and, later, onto the screen.
//!
//! Where a slice lands in the atlas is `pack`'s business and changes nothing that is drawn. Several folders can be
//! loaded as one set (`load_packs`): a game's own objects on top of the shared ones.
//!
//! The atlas alpha channel says what a pixel is: 0 empty, 255 plain, otherwise `2 + lamp + 2 * blink`, where `lamp` is 1
//! for a colour that glows and `blink` is 1 + the index of the blinking lamp it belongs to (0 for none).

use crate::sprites::{self, SpriteSet};
use serde::Deserialize;
use crate::files;
use std::{io::Cursor, path::{Path, PathBuf}};

pub const ATLAS_W: u32 = 4096;
pub const MAX_BLINKS: usize = 64;

#[derive(Deserialize)]
struct ManifestJson {
    refs: Vec<RefView>,
    background: [u8; 3],
    /// Optional: ids of an earlier pack that this pack's objects of the same id take the place of (`load_packs`).
    #[serde(default)]
    replace: Vec<String>,
    objects: Vec<ObjectJson>,
}

/// One view the JavaScript renderer was asked to draw, for comparing.
#[derive(Deserialize, Clone, Copy, PartialEq)]
pub struct RefView {
    pub turn: f32,
    pub t: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ObjectJson {
    id: String,
    w: u32,
    h: u32,
    count: u32,
    view: u32,
    pos: [f32; 2],
    shadow_slice: u32,
    light_scale: u32,
    #[serde(rename = "loop")]
    loop_secs: f32,
    fps: f32,
    rate: f32,
    bob: Option<Vec<f32>>,
    /// Optional: the object this one is a redrawn size of, and how many times its size.
    #[serde(default)]
    of: Option<String>,
    #[serde(default)]
    size: Option<f32>,
    /// Optional: how much the object bends in the wind, 0..1.
    #[serde(default)]
    sway: f32,
    /// Optional: what cannot be walked through, in px round the pivot: a radius, or `[halfWidth, halfDepth]`.
    #[serde(default)]
    solid: Option<SolidJson>,
    parts: Vec<PartJson>,
    paints: Vec<PaintJson>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SolidJson {
    Round(f32),
    Box([f32; 2]),
}

/// The part of an object nothing can walk through, measured from its pivot, as tools/export.js writes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Solid {
    /// A round trunk or base of this radius in px.
    Round(f32),
    /// A box: half its width (along the slices' x) and half its depth (along their y), in px. It turns with the object.
    Box([f32; 2]),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PartJson {
    w: u32,
    h: u32,
    count: u32,
    at: [f32; 2],
    z: i32,
    fps: f32,
    turn: Option<Vec<f32>>,
    move_x: Option<Vec<f32>>,
    move_y: Option<Vec<f32>>,
    lift: Option<Vec<f32>>,
}

#[derive(Deserialize)]
struct PaintJson {
    emissive: Vec<[u8; 3]>,
    blink: Vec<BlinkJson>,
    frames: Vec<String>,
    parts: Vec<Vec<String>>,
}

#[derive(Deserialize)]
struct BlinkJson {
    c: [u8; 3],
    off: [u8; 3],
    period: f32,
    on: f32,
    phase: f32,
}

/// Where one trimmed slice sits in the atlas. `w == 0` means the slice has no pixels.
#[derive(Clone, Copy, Default)]
pub struct Slice {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
    /// Top-left of the trimmed rectangle, measured from the slice's pivot (its centre).
    pub ox: i16,
    pub oy: i16,
}

/// The slices of one sheet, bottom first.
pub struct Sheet {
    pub slices: Vec<Slice>,
}

#[allow(dead_code)]
pub struct Part {
    pub w: u32,
    pub h: u32,
    pub count: u32,
    pub at: [f32; 2],
    pub z: i32,
    pub fps: f32,
    pub turn: Option<Vec<f32>>,
    pub move_x: Option<Vec<f32>>,
    pub move_y: Option<Vec<f32>>,
    pub lift: Option<Vec<f32>>,
}

pub struct Paint {
    /// Body sheets, one per animation frame.
    pub frames: Vec<Sheet>,
    /// For each part, its sheets, one per animation frame.
    pub parts: Vec<Vec<Sheet>>,
    /// Index of this paint's first blinking lamp in `Assets::blinks`.
    pub blink_base: u32,
}

pub struct ObjectDef {
    pub id: String,
    /// The object this is a size of: its own id unless the exporter redrew it from another (`maple@2` is of `maple`).
    pub of: String,
    /// How many times the size of `of` it is drawn: 1 for an object as its page gives it.
    pub size: f32,
    /// The pack it came from: an index into `Assets::dirs`.
    pub pack: usize,
    pub w: u32,
    pub h: u32,
    pub count: u32,
    pub view: u32,
    pub pos: [f32; 2],
    pub shadow_slice: u32,
    pub light_scale: u32,
    pub loop_secs: f32,
    pub fps: f32,
    pub rate: f32,
    pub bob: Option<Vec<f32>>,
    /// How much the object bends in the wind and away from pushers: 0 not at all (the default), 1 fully.
    pub sway: f32,
    /// The part nothing can walk through, when objects.json gives one: `"solid": 3` is a circle of radius 3,
    /// `"solid": [16, 2]` a box 32 wide and 4 deep. `collide::World::from_scene` makes the shapes.
    pub solid: Option<Solid>,
    pub parts: Vec<Part>,
    pub paints: Vec<Paint>,
    /// Furthest any pixel can be from the pivot, in px, with the parts in any position.
    pub radius: f32,
    /// Slices from the ground to the top of the tallest part.
    pub top: u32,
}

impl ObjectDef {
    /// A box round the pixels of the lowest slice that has any: a stand-in `solid` for an object whose art gives
    /// none (`Object::solid` takes it).
    pub fn footprint(&self) -> Solid {
        let ground = self.paints.first().and_then(|p| p.frames.first()).and_then(|f| f.slices.iter().find(|s| s.w > 0));
        match ground {
            Some(s) => {
                let far = |o: i16, n: u16| (o as f32).abs().max((o as f32 + n as f32).abs());
                Solid::Box([far(s.ox, s.w), far(s.oy, s.h)])
            }
            None => Solid::Box([self.w as f32 * 0.5, self.h as f32 * 0.5]),
        }
    }

    /// A sampled motion curve at time `t`, blended between samples.
    pub fn curve(&self, v: &Option<Vec<f32>>, t: f32) -> f32 {
        let Some(v) = v else { return 0.0 };
        let x = t.rem_euclid(self.loop_secs) * self.rate;
        let i = (x.floor() as usize).min(v.len() - 2);
        let f = x - i as f32;
        v[i] + (v[i + 1] - v[i]) * f
    }

    /// A sampled motion curve at time `t` that jumps from value to value (whole slices of lift).
    pub fn step(&self, v: &Option<Vec<f32>>, t: f32) -> f32 {
        let Some(v) = v else { return 0.0 };
        let x = t.rem_euclid(self.loop_secs) * self.rate + 1e-3;
        v[(x.floor() as usize).min(v.len() - 1)]
    }
}

#[derive(Clone, Copy)]
pub struct Blink {
    pub off: [u8; 3],
    pub period: f32,
    pub on: f32,
    pub phase: f32,
}

pub struct Assets {
    pub defs: Vec<ObjectDef>,
    pub refs: Vec<RefView>,
    pub background: [u8; 3],
    pub atlas: Vec<u8>,
    pub atlas_h: u32,
    pub blinks: Vec<Blink>,
    pub slice_count: usize,
    /// Flat sprite sheets; none at all when there is no sprites folder.
    pub sprites: SpriteSet,
    /// The folders the objects were loaded from, in the order they were given (`ObjectDef::pack` is an index here).
    pub dirs: Vec<PathBuf>,
}

impl Assets {
    pub fn def(&self, id: &str) -> Option<usize> {
        self.defs.iter().position(|d| d.id == id)
    }

    /// The object `def` at about `want` times its drawn size: whichever of the sizes the exporter redrew it at
    /// (itself among them) is nearest. Drawing that one at `Object::scale` 1 keeps every pixel on screen one size,
    /// which scaling an object when it is drawn does not.
    pub fn sized(&self, def: usize, want: f32) -> usize {
        let of = &self.defs[def].of;
        let mut best = (def, f32::MAX);
        for (n, d) in self.defs.iter().enumerate().filter(|(_, d)| &d.of == of) {
            let off = (d.size - want).abs();
            if off < best.1 {
                best = (n, off);
            }
        }
        best.0
    }
}

pub fn read_png(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let mut reader = png::Decoder::new(Cursor::new(files::read(path)?)).read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let (w, h) = (reader.info().width, reader.info().height);
    if reader.info().color_type != png::ColorType::Rgba || reader.info().bit_depth != png::BitDepth::Eight {
        return Err(format!("{}: expected an 8-bit RGBA sheet", path.display()));
    }
    let mut buf = vec![0u8; (w * h * 4) as usize];
    reader.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((buf, w, h))
}

/// Places rectangles (`[width, height]`) in a strip `width` px wide, as short as it can make it. Returns where the
/// top-left corner of each goes, in the order they were given, and the height used. The same sizes always give the
/// same places.
///
/// A skyline packer. The tallest rectangles go first, and each is put where it sits lowest on what is there already
/// (the leftmost of equal places). A row of slices no longer costs the height of its tallest one all the way along:
/// the next rectangles rest on each slice's own top edge. A rectangle with no area gets `[0, 0]` and takes no room.
pub fn pack(sizes: &[[u32; 2]], width: u32) -> Result<(Vec<[u32; 2]>, u32), String> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| (std::cmp::Reverse(sizes[i][1]), std::cmp::Reverse(sizes[i][0]), i));
    // the outline of what has been placed, left to right: a step starts at x, is y high and runs to the next step
    let mut sky: Vec<[u32; 2]> = vec![[0, 0]];
    let mut places = vec![[0u32; 2]; sizes.len()];
    let mut height = 0;
    for i in order {
        let [w, h] = sizes[i];
        if w == 0 || h == 0 {
            continue;
        }
        if w > width {
            return Err(format!("a picture {w} px wide does not fit an atlas {width} px wide"));
        }
        // try the left edge of every step: the rectangle rests on the highest step under it
        let mut best = (u32::MAX, 0);
        for a in 0..sky.len() {
            let x = sky[a][0];
            if x + w > width {
                break;
            }
            let mut top = 0;
            for step in &sky[a..] {
                if step[0] >= x + w || top >= best.0 {
                    break;
                }
                top = top.max(step[1]);
            }
            if top < best.0 {
                best = (top, a);
            }
        }
        let (top, a) = best;
        let x = sky[a][0];
        // the steps under it are replaced by its top edge; what sticks out of the last one stays a step
        let mut b = a;
        let mut last = 0;
        while b < sky.len() && sky[b][0] < x + w {
            last = sky[b][1];
            b += 1;
        }
        let next = sky.get(b).map_or(width, |s| s[0]);
        sky.splice(a..b, [[x, top + h], [x + w, last]].into_iter().take(if next > x + w { 2 } else { 1 }));
        if a > 0 && sky[a - 1][1] == sky[a][1] {
            sky.remove(a);
        }
        places[i] = [x, top];
        height = height.max(top + h);
    }
    Ok((places, height))
}

/// A trimmed slice that waits for its place in the atlas: its size, and where its pixels start in the buffer all cuts share.
struct Cut {
    w: u32,
    h: u32,
    from: usize,
}

/// An object as its pack gives it, before the atlas is packed: its slices have no place yet (`cuts` are those with
/// pixels, in the order `slices_of` walks them) and its paints
/// no `blink_base` (`blinks` has each paint's lamps).
struct Loaded {
    def: ObjectDef,
    cuts: Vec<Cut>,
    blinks: Vec<Vec<Blink>>,
}

/// Every slice of an object in one fixed order: paint by paint, the body's frames and then each part's.
fn slices_of(def: &mut ObjectDef) -> impl Iterator<Item = &mut Slice> {
    def.paints.iter_mut().flat_map(|p| p.frames.iter_mut().chain(p.parts.iter_mut().flatten())).flat_map(|s| s.slices.iter_mut())
}

/// Trims every slice of a sheet and keeps its pixels in `out` as the atlas will hold them, marking lamp and blink pixels in the alpha channel.
fn cut_sheet(cuts: &mut Vec<Cut>, out: &mut Vec<u8>, dir: &Path, name: &str, w: u32, h: u32, count: u32, emissive: &[[u8; 3]], blink: &[BlinkJson]) -> Result<(Sheet, f32), String> {
    let (px, sw, sh) = read_png(&dir.join(name))?;
    if sw != w * count || sh != h {
        return Err(format!("{name}: sheet is {sw} x {sh}, expected {} x {h}", w * count));
    }
    let (hw, hh) = ((w / 2) as i32, (h / 2) as i32);
    let mut slices = Vec::with_capacity(count as usize);
    let mut reach = 0f32;
    for z in 0..count {
        let at = |x: u32, y: u32| ((y * sw + z * w + x) * 4) as usize;
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for y in 0..h {
            for x in 0..w {
                if px[at(x, y) + 3] != 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
        if x1 == 0 {
            slices.push(Slice::default());
            continue;
        }
        let (bw, bh) = (x1 - x0, y1 - y0);
        let from = out.len();
        out.resize(from + (bw * bh * 4) as usize, 0);
        let cut = &mut out[from..];
        for y in 0..bh {
            for x in 0..bw {
                let s = at(x0 + x, y0 + y);
                if px[s + 3] == 0 {
                    continue;
                }
                let c = [px[s], px[s + 1], px[s + 2]];
                let lamp = emissive.contains(&c) as u8;
                let b = blink.iter().position(|b| b.c == c).map_or(0, |i| i as u8 + 1);
                let d = ((y * bw + x) * 4) as usize;
                cut[d..d + 3].copy_from_slice(&c);
                cut[d + 3] = if lamp == 0 && b == 0 { 255 } else { 2 + lamp + 2 * b };
            }
        }
        cuts.push(Cut { w: bw, h: bh, from });
        for (cx, cy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            let (dx, dy) = (cx as f32 - hw as f32, cy as f32 - hh as f32);
            reach = reach.max((dx * dx + dy * dy).sqrt());
        }
        // x and y are filled in when the atlas is packed
        slices.push(Slice { x: 0, y: 0, w: bw as u16, h: bh as u16, ox: (x0 as i32 - hw) as i16, oy: (y0 as i32 - hh) as i16 });
    }
    Ok((Sheet { slices }, reach))
}

/// Reads one pack's `objects.json` and its sheets. `pack` is the folder's place in the list being loaded; the pixels
/// of the trimmed slices are added to `px`.
fn read_pack(dir: &Path, pack: usize, px: &mut Vec<u8>) -> Result<(ManifestJson, Vec<Loaded>), String> {
    let text = files::read_text(&dir.join("objects.json"))
        .map_err(|e| format!("{e}. The assets folder is rebuilt with tools/export.js and tools/make-sprites.js: see the README."))?;
    let mut manifest: ManifestJson = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", dir.join("objects.json").display()))?;
    let mut all = Vec::new();
    for o in std::mem::take(&mut manifest.objects) {
        let mut cuts = Vec::new();
        let mut blinks = Vec::new();
        let mut paints = Vec::new();
        let mut radius = 0f32;
        for p in &o.paints {
            blinks.push(p.blink.iter().map(|b| Blink { off: b.off, period: b.period, on: b.on, phase: b.phase }).collect());
            let mut frames = Vec::new();
            for name in &p.frames {
                let (sheet, reach) = cut_sheet(&mut cuts, px, dir, name, o.w, o.h, o.count, &p.emissive, &p.blink)?;
                radius = radius.max(reach);
                frames.push(sheet);
            }
            let mut parts = Vec::new();
            for (n, names) in p.parts.iter().enumerate() {
                let part = o.parts.get(n).ok_or_else(|| format!("{}: paint has more part sheets than parts", o.id))?;
                let mut sheets = Vec::new();
                for name in names {
                    let (sheet, reach) = cut_sheet(&mut cuts, px, dir, name, part.w, part.h, part.count, &p.emissive, &p.blink)?;
                    // a part can sit anywhere its motion takes it: allow for the pivot offset plus a few px of travel
                    let (dx, dy) = (part.at[0] + 0.5 - (o.w / 2) as f32, part.at[1] + 0.5 - (o.h / 2) as f32);
                    radius = radius.max(reach + (dx * dx + dy * dy).sqrt() + 8.0);
                    sheets.push(sheet);
                }
                parts.push(sheets);
            }
            paints.push(Paint { frames, parts, blink_base: 0 });
        }
        let top = o.parts.iter().map(|p| (p.z + p.count as i32 + 1).max(0) as u32).max().unwrap_or(0).max(o.count);
        let def = ObjectDef {
            of: o.of.unwrap_or_else(|| o.id.clone()),
            size: o.size.filter(|s| *s > 0.0 && s.is_finite()).unwrap_or(1.0),
            id: o.id,
            pack,
            w: o.w,
            h: o.h,
            count: o.count,
            view: o.view,
            pos: o.pos,
            shadow_slice: o.shadow_slice,
            light_scale: o.light_scale.clamp(1, 3),
            loop_secs: o.loop_secs.max(1e-3),
            fps: o.fps,
            rate: o.rate,
            bob: o.bob,
            sway: if o.sway.is_finite() { o.sway.clamp(0.0, 1.0) } else { 0.0 },
            // a size that is not a positive number is no solid at all
            solid: match o.solid {
                Some(SolidJson::Round(r)) if r > 0.0 && r.is_finite() => Some(Solid::Round(r)),
                Some(SolidJson::Box(b)) if b.iter().all(|v| *v > 0.0 && v.is_finite()) => Some(Solid::Box(b)),
                _ => None,
            },
            parts: o
                .parts
                .into_iter()
                .map(|p| Part { w: p.w, h: p.h, count: p.count, at: p.at, z: p.z, fps: p.fps, turn: p.turn, move_x: p.move_x, move_y: p.move_y, lift: p.lift })
                .collect(),
            paints,
            radius: radius + 2.0,
            top,
        };
        all.push(Loaded { def, cuts, blinks });
    }
    Ok((manifest, all))
}

/// Puts the objects of a later pack (`more`, read from `dir`, which may `replace` the ids named) after those of the
/// packs before it. An object that takes the place of an earlier one gets its index, so nothing else moves.
fn add_pack(all: &mut Vec<Loaded>, more: Vec<Loaded>, replace: &[String], pack: usize, dirs: &[&Path]) -> Result<(), String> {
    let (before, dir) = (all.len(), dirs[pack]);
    let mut replaced = Vec::new();
    for l in more {
        match all[..before].iter().position(|e| e.def.id == l.def.id) {
            Some(n) if replace.contains(&l.def.id) || replace.contains(&l.def.of) => {
                replaced.push(l.def.of.clone());
                all[n] = l;
            }
            Some(n) => {
                return Err(format!(
                    "object {id} is in both {} and {}: an id may be in one pack only. Give the later one a new id. If it is meant to be drawn instead of the first one (a re-skin), export its pack with --replace {of}",
                    dirs[all[n].def.pack].display(),
                    dir.display(),
                    id = l.def.id,
                    of = l.def.of,
                ))
            }
            None => all.push(l),
        }
    }
    // a re-skin has to bring every size of the object, or Assets::sized would hand out the old look at some sizes
    if let Some(old) = all[..before].iter().find(|e| e.def.pack != pack && replaced.contains(&e.def.of)) {
        return Err(format!(
            "{} replaces {} but not {}, which {} has: give the object the same sizes in its page",
            dir.display(),
            old.def.of,
            old.def.id,
            dirs[old.def.pack].display()
        ));
    }
    Ok(())
}

/// Packs the slices of every object into the atlas, numbers the blinking lamps and loads the flat sprites.
fn finish(mut all: Vec<Loaded>, px: Vec<u8>, dirs: &[&Path], refs: Vec<RefView>, background: [u8; 3], sprites: SpriteSet) -> Result<Assets, String> {
    let sizes: Vec<[u32; 2]> = all.iter().flat_map(|l| l.cuts.iter().map(|c| [c.w, c.h])).collect();
    let (places, used) = pack(&sizes, ATLAS_W)?;
    let atlas_h = used.max(1);
    // a slice says where it is in 16 bits
    if atlas_h > u16::MAX as u32 {
        return Err(format!("the slices need an atlas {ATLAS_W} x {atlas_h} px, more than any GPU takes: load fewer or smaller objects"));
    }
    let mut atlas = vec![0u8; (atlas_h * ATLAS_W * 4) as usize];
    let mut blinks = Vec::new();
    let mut slice_count = 0;
    let mut defs = Vec::with_capacity(all.len());
    let mut place = places.iter();
    for Loaded { mut def, cuts, blinks: lamps } in all.drain(..) {
        for (paint, lamps) in def.paints.iter_mut().zip(lamps) {
            paint.blink_base = blinks.len() as u32;
            blinks.extend(lamps);
        }
        let mut cuts = cuts.iter();
        for slice in slices_of(&mut def) {
            slice_count += 1;
            if slice.w == 0 {
                continue;
            }
            let (cut, at) = (cuts.next().expect("a cut for every slice with pixels"), place.next().expect("a place for every cut"));
            (slice.x, slice.y) = (at[0] as u16, at[1] as u16);
            let line = (cut.w * 4) as usize;
            for y in 0..cut.h {
                let (from, to) = (cut.from + y as usize * line, (((at[1] + y) * ATLAS_W + at[0]) * 4) as usize);
                atlas[to..to + line].copy_from_slice(&px[from..from + line]);
            }
        }
        defs.push(def);
    }
    if blinks.len() > MAX_BLINKS {
        let from: Vec<String> = dirs.iter().map(|d| d.display().to_string()).collect();
        return Err(format!("{} blinking lamps in {}, the shader has room for {MAX_BLINKS}", blinks.len(), from.join(" and ")));
    }
    Ok(Assets { defs, refs, background, atlas, atlas_h, blinks, slice_count, sprites, dirs: dirs.iter().map(|d| d.to_path_buf()).collect() })
}

/// Loads the objects from `dir` and the flat sprites from `sprites` (a folder holding a `sprites.json`), or from
/// `dir/sprites` if that exists when no folder is named. No sprites is not an error.
pub fn load(dir: &Path, sprites: Option<&Path>) -> Result<Assets, String> {
    load_packs(&[dir], sprites)
}

/// Loads several packs (folders that `tools/export.js --out` wrote) as one set of assets: the objects of the first,
/// then those of the second, and so on. A game names the shared `assets` folder and then a folder with only the
/// objects of its own; nothing of the first has to be exported again.
///
/// - The objects of an earlier pack keep the index they have when that pack is loaded alone, so level files, saves
///   and `Assets::def` results made with it stay right.
/// - An id that is in two packs is an error, unless the later pack says it means it: `"replace": ["lantern"]` in its
///   objects.json (`tools/export.js --replace lantern` writes that) puts its `lantern`, and every size of it, in the
///   place of the earlier one, at the same index. That is a re-skin.
/// - `Assets::background` is the last pack's. The views of the reference pictures (`Assets::refs`) must be the same
///   in every pack; they are unless a pack was made with another version of the exporter.
/// - Blinking lamps of all packs together must fit in `MAX_BLINKS`.
/// - Flat sprites: with `sprites` named, that folder alone. Otherwise the `sprites` folder of every pack that has
///   one, in the same order and by the same rules (`sprites::load_packs`).
pub fn load_packs(dirs: &[&Path], sprites: Option<&Path>) -> Result<Assets, String> {
    let mut all: Vec<Loaded> = Vec::new();
    let mut px = Vec::new();
    let mut shared: Option<(Vec<RefView>, [u8; 3])> = None;
    for (n, dir) in dirs.iter().enumerate() {
        // the same folder twice (a game's `--assets` naming a pack it loads anyway) would only clash with itself
        if dirs[..n].contains(dir) {
            return Err(format!("the assets folder {} is named twice: each pack is loaded once", dir.display()));
        }
        let (manifest, more) = read_pack(dir, n, &mut px)?;
        if let Some((refs, _)) = &shared {
            if *refs != manifest.refs {
                return Err(format!("{} and {} have reference pictures from different views: export both with the same tools/export.js", dirs[0].display(), dir.display()));
            }
        }
        shared = Some((manifest.refs, manifest.background));
        add_pack(&mut all, more, &manifest.replace, n, dirs)?;
    }
    let (refs, background) = shared.ok_or("no assets folder was named")?;
    let sprites = match sprites {
        Some(folder) => sprites::load(folder)?,
        None => {
            let folders: Vec<_> = dirs.iter().map(|d| d.join("sprites")).filter(|d| files::is_file(&d.join("sprites.json"))).collect();
            sprites::load_packs(&folders.iter().map(|d| d.as_path()).collect::<Vec<_>>())?
        }
    };
    finish(all, px, dirs, refs, background, sprites)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rectangles of mixed sizes from a fixed seed: mostly small, a few large, like slices.
    fn mixed(n: usize, mut seed: u32) -> Vec<[u32; 2]> {
        let mut next = move |most: u32| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) % most
        };
        (0..n).map(|i| if i % 37 == 0 { [1 + next(900), 1 + next(400)] } else { [1 + next(60), 1 + next(60)] }).collect()
    }

    /// The packer this one replaced, for comparing: rows as tall as their tallest rectangle, in the order given.
    fn shelf_places(sizes: &[[u32; 2]], width: u32) -> (Vec<[u32; 2]>, u32) {
        let (mut x, mut y, mut row) = (0, 0, 0);
        let mut places = Vec::new();
        for &[w, h] in sizes {
            if x + w > width {
                (x, y, row) = (0, y + row, 0);
            }
            places.push([x, y]);
            x += w;
            row = row.max(h);
        }
        (places, y + row)
    }

    fn shelves(sizes: &[[u32; 2]], width: u32) -> u32 {
        shelf_places(sizes, width).1
    }

    /// An atlas as a picture at a quarter of its size, for looking at how full it is: empty room is dark blue.
    fn atlas_picture(file: &str, cuts: &[&Cut], px: &[u8], places: &[[u32; 2]], height: u32) {
        let (w, h) = (ATLAS_W / 4, height.div_ceil(4));
        let mut out: Vec<u8> = [16, 20, 44, 255].repeat((w * h) as usize);
        for (cut, at) in cuts.iter().zip(places) {
            for y in (0..cut.h).filter(|y| (at[1] + y) % 4 == 0) {
                for x in (0..cut.w).filter(|x| (at[0] + x) % 4 == 0) {
                    let from = cut.from + ((y * cut.w + x) * 4) as usize;
                    let to = (((at[1] + y) / 4 * w + (at[0] + x) / 4) * 4) as usize;
                    // a slice's own empty pixels are grey: room the atlas holds but nothing is drawn from
                    out[to..to + 3].copy_from_slice(if px[from + 3] == 0 { &[70, 74, 84] } else { &px[from..from + 3] });
                }
            }
        }
        crate::render::write_png(Path::new(file), &out, w, h).unwrap();
    }

    /// Nothing sticks out of the strip and no two rectangles share a pixel.
    fn check(sizes: &[[u32; 2]], width: u32) -> u32 {
        let (places, height) = pack(sizes, width).unwrap();
        assert_eq!(places.len(), sizes.len());
        let mut taken = vec![false; (width * height) as usize];
        let mut top = 0;
        for (&[w, h], &[x, y]) in sizes.iter().zip(&places) {
            if w == 0 || h == 0 {
                continue;
            }
            assert!(x + w <= width && y + h <= height, "{w} x {h} at {x},{y} is outside {width} x {height}");
            for py in y..y + h {
                for px in x..x + w {
                    let i = (py * width + px) as usize;
                    assert!(!taken[i], "two rectangles share pixel {px},{py}");
                    taken[i] = true;
                }
            }
            top = top.max(y + h);
        }
        assert_eq!(top, height, "the height is where the lowest rectangle ends");
        height
    }

    #[test]
    fn packed_rectangles_do_not_overlap_and_stay_inside() {
        for (n, seed, width) in [(1, 1, 64), (40, 2, 64), (500, 3, 256), (3000, 4, 1024), (3000, 5, 4096), (200, 6, 901)] {
            let sizes: Vec<[u32; 2]> = mixed(n, seed).into_iter().map(|[w, h]| [w.min(width), h]).collect();
            check(&sizes, width);
        }
        // equal cells, a single rectangle as wide as the strip, and rectangles with no area
        check(&[[16, 16]; 100], 64);
        check(&[[64, 3], [64, 5], [1, 9]], 64);
        assert_eq!(pack(&[[0, 5], [4, 0], [3, 3]], 8).unwrap(), (vec![[0, 0], [0, 0], [0, 0]], 3));
        assert_eq!(pack(&[], 8).unwrap(), (vec![], 0));
    }

    #[test]
    fn packing_is_deterministic() {
        let sizes = mixed(2000, 9);
        assert_eq!(pack(&sizes, 1024).unwrap(), pack(&sizes, 1024).unwrap());
        // equal rectangles are told apart by their place in the list alone
        let (places, _) = pack(&[[8, 8]; 6], 32).unwrap();
        assert_eq!(places, [[0, 0], [8, 0], [16, 0], [24, 0], [0, 8], [8, 8]]);
    }

    #[test]
    fn packing_reuses_the_room_above_short_rectangles() {
        // a tall one, then short ones: rows put one beside it and the rest under it, here they all stack beside it
        let sizes = [[10, 40], [30, 10], [30, 10], [30, 10], [30, 10]];
        assert_eq!(shelves(&sizes, 40), 70);
        assert_eq!(check(&sizes, 40), 40);
        for (n, seed, width) in [(3000, 4, 1024), (3000, 5, 4096), (7000, 6, 4096)] {
            let sizes = mixed(n, seed);
            let (old, new) = (shelves(&sizes, width), check(&sizes, width));
            let area: u32 = sizes.iter().map(|s| s[0] * s[1]).sum();
            assert!(new < old, "{new} rows against {old} from rows of shelves");
            assert!(new >= area.div_ceil(width));
        }
    }

    #[test]
    fn a_rectangle_wider_than_the_atlas_is_an_error() {
        assert!(pack(&[[65, 2]], 64).unwrap_err().contains("65 px wide"));
    }

    const SHARED: &str = "assets";
    const OWN: &str = "examples/lamplighter/assets";

    /// The pixels of every slice of an object, read out of the atlas: what is drawn, wherever the packer put it.
    fn pixels(a: &Assets, def: usize) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        for p in &a.defs[def].paints {
            for s in p.frames.iter().chain(p.parts.iter().flatten()).flat_map(|sheet| &sheet.slices) {
                let mut px = Vec::new();
                for y in 0..s.h as u32 {
                    let from = (((s.y as u32 + y) * ATLAS_W + s.x as u32) * 4) as usize;
                    px.extend_from_slice(&a.atlas[from..from + s.w as usize * 4]);
                }
                out.push(px);
            }
        }
        out
    }

    #[test]
    fn a_second_pack_comes_after_the_first_and_moves_nothing() {
        let first = load(Path::new(SHARED), None).unwrap();
        let own = load(Path::new(OWN), None).unwrap();
        let both = load_packs(&[Path::new(SHARED), Path::new(OWN)], None).unwrap();
        assert_eq!(both.defs.len(), first.defs.len() + own.defs.len());
        for (alone, at, pack) in [(&first, 0, 0), (&own, first.defs.len(), 1)] {
            for (n, d) in alone.defs.iter().enumerate() {
                let b = &both.defs[at + n];
                assert_eq!((b.id.as_str(), b.of.as_str(), b.size, b.pack), (d.id.as_str(), d.of.as_str(), d.size, pack));
                assert_eq!(both.def(&d.id), Some(at + n), "{} keeps its place", d.id);
                // the lamps of the first pack keep their numbers, those of the second follow them
                let lamps = if pack == 0 { 0 } else { first.blinks.len() as u32 };
                assert!(b.paints.iter().zip(&d.paints).all(|(x, y)| x.blink_base == y.blink_base + lamps));
                assert!(pixels(&both, at + n) == pixels(alone, n), "{} is drawn from the same pixels", d.id);
            }
        }
        assert!(own.defs.iter().all(|d| first.def(&d.id).is_none()), "the game's folder holds only what the shared one has not");
        assert_eq!(both.blinks.len(), first.blinks.len() + own.blinks.len());
        assert_eq!(both.slice_count, first.slice_count + own.slice_count);
        assert!(both.refs == first.refs && both.background == own.background);
        assert_eq!(both.dirs, [PathBuf::from(SHARED), PathBuf::from(OWN)]);
        // sizes are found across packs by what an object is a size of
        let out = both.def("lantern-out").unwrap();
        assert_eq!(both.sized(out, 1.5), both.def("lantern-out@1.5").unwrap());
        assert_eq!(both.sized(both.def("lantern").unwrap(), 1.0), first.def("lantern").unwrap());
        // the shared flat sprites come along, as they do alone
        assert!(both.sprites.sheets.iter().map(|s| &s.id).eq(first.sprites.sheets.iter().map(|s| &s.id)) && !both.sprites.sheets.is_empty());
        // and in the atlas of both no two slices share a pixel
        let mut taken = vec![false; (ATLAS_W * both.atlas_h) as usize];
        for d in &both.defs {
            for s in d.paints.iter().flat_map(|p| p.frames.iter().chain(p.parts.iter().flatten())).flat_map(|sheet| &sheet.slices) {
                for y in s.y as u32..s.y as u32 + s.h as u32 {
                    for x in s.x as u32..s.x as u32 + s.w as u32 {
                        assert!(!std::mem::replace(&mut taken[(y * ATLAS_W + x) as usize], true), "{}: two slices share pixel {x},{y}", d.id);
                    }
                }
            }
        }
    }

    #[test]
    fn the_same_id_in_two_packs_is_an_error_that_says_what_to_do() {
        // a copy of the game's objects.json in another folder: the ids clash before any sheet is looked for
        let dir = std::env::temp_dir().join(format!("susuki-same-id-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sheets")).unwrap();
        for file in std::fs::read_dir(Path::new(OWN).join("sheets")).unwrap() {
            let file = file.unwrap();
            std::fs::copy(file.path(), dir.join("sheets").join(file.file_name())).unwrap();
        }
        std::fs::copy(Path::new(OWN).join("objects.json"), dir.join("objects.json")).unwrap();
        let e = load_packs(&[Path::new(OWN), &dir], None).err().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(e.contains("object lantern-out is in both") && e.contains("--replace lantern-out"), "{e}");
        // one folder named twice is said as that
        let e = load_packs(&[Path::new(OWN), Path::new(OWN)], None).err().unwrap();
        assert!(e.contains("named twice"), "{e}");
    }

    /// An object with no pictures: one paint with `lamps` blinking lamps.
    fn fake(id: &str, pack: usize, lamps: usize) -> Loaded {
        let def = ObjectDef {
            id: id.to_string(),
            of: id.split('@').next().unwrap().to_string(),
            size: 1.0,
            pack,
            w: 1,
            h: 1,
            count: 1,
            view: 1,
            pos: [0.0; 2],
            shadow_slice: 0,
            light_scale: 1,
            loop_secs: 1.0,
            fps: 8.0,
            rate: 1.0,
            bob: None,
            sway: 0.0,
            solid: None,
            parts: Vec::new(),
            paints: vec![Paint { frames: Vec::new(), parts: Vec::new(), blink_base: 0 }],
            radius: 1.0,
            top: 1,
        };
        Loaded { def, cuts: Vec::new(), blinks: vec![vec![Blink { off: [0; 3], period: 1.0, on: 0.5, phase: 0.0 }; lamps]] }
    }

    fn two(first: &[(&str, usize)], second: &[(&str, usize)], replace: &[&str]) -> Result<Assets, String> {
        let dirs = [Path::new("a"), Path::new("b")];
        let mut all: Vec<Loaded> = first.iter().map(|(id, lamps)| fake(id, 0, *lamps)).collect();
        let replace: Vec<String> = replace.iter().map(|s| s.to_string()).collect();
        add_pack(&mut all, second.iter().map(|(id, lamps)| fake(id, 1, *lamps)).collect(), &replace, 1, &dirs)?;
        finish(all, Vec::new(), &dirs, Vec::new(), [0; 3], SpriteSet::empty())
    }

    #[test]
    fn a_pack_that_says_so_replaces_an_object_where_it_is() {
        let first = [("rock", 0), ("lantern", 2), ("lantern@1.5", 2), ("car", 1)];
        let a = two(&first, &[("lantern", 1), ("lantern@1.5", 1), ("own", 3)], &["lantern"]).unwrap();
        let got: Vec<(&str, usize, u32)> = a.defs.iter().map(|d| (d.id.as_str(), d.pack, d.paints[0].blink_base)).collect();
        // the lamps of the lantern that was replaced are gone, and take up none of the shader's room
        assert_eq!(got, [("rock", 0, 0), ("lantern", 1, 0), ("lantern@1.5", 1, 1), ("car", 0, 2), ("own", 1, 3)]);
        assert_eq!(a.blinks.len(), 6);
        // without saying so it is an error, and so is a re-skin that leaves a size of the object as it was
        let e = two(&first, &[("lantern", 1)], &[]).err().unwrap();
        assert!(e.contains("object lantern is in both a and b") && e.contains("--replace lantern"), "{e}");
        let e = two(&first, &[("lantern", 1)], &["lantern"]).err().unwrap();
        assert!(e.contains("b replaces lantern but not lantern@1.5"), "{e}");
        // naming an id nothing earlier has changes nothing
        assert_eq!(two(&first, &[("own", 0)], &["own"]).unwrap().defs.len(), 5);
    }

    #[test]
    fn the_lamps_of_all_packs_together_must_fit() {
        assert_eq!(two(&[("a", 40)], &[("b", 24)], &[]).unwrap().blinks.len(), MAX_BLINKS);
        let e = two(&[("a", 40)], &[("b", 25)], &[]).err().unwrap();
        assert!(e.contains("65 blinking lamps in a and b"), "{e}");
    }

    #[test]
    fn the_background_is_the_last_packs_and_the_reference_views_must_agree() {
        let text = files::read_text(&Path::new(OWN).join("objects.json")).unwrap();
        let mut json: serde_json::Value = serde_json::from_str(&text).unwrap();
        json["objects"] = serde_json::json!([]);
        json["background"] = serde_json::json!([1, 2, 3]);
        let dir = std::env::temp_dir().join(format!("susuki-packs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("objects.json"), json.to_string()).unwrap();
        let a = load_packs(&[Path::new(OWN), &dir], None).unwrap();
        assert_eq!(a.background, [1, 2, 3]);
        assert_eq!(load_packs(&[&dir, Path::new(OWN)], None).unwrap().background, load(Path::new(OWN), None).unwrap().background);
        json["refs"] = serde_json::json!([{ "turn": 90, "t": 0 }]);
        std::fs::write(dir.join("objects.json"), json.to_string()).unwrap();
        let e = load_packs(&[Path::new(OWN), &dir], None).err().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(e.contains("different views"), "{e}");
        assert!(load_packs(&[], None).is_err());
    }

    /// The atlas each asset folder of the repository needs, with the old packer and with this one, and how long
    /// loading takes: `cargo test --release --lib atlas_report -- --ignored --nocapture`. It also writes both atlases
    /// as pictures, out/atlas-NAME-rows.png and out/atlas-NAME-skyline.png.
    #[test]
    #[ignore]
    fn atlas_report() {
        for dir in ["assets", "examples/lamplighter/assets", "examples/rainstrike/art", "examples/viraj/art"] {
            let dir = Path::new(dir);
            if !files::is_file(&dir.join("objects.json")) {
                println!("{}: no objects.json", dir.display());
                continue;
            }
            let start = std::time::Instant::now();
            let mut px = Vec::new();
            let (_, all) = read_pack(dir, 0, &mut px).unwrap();
            let read = start.elapsed().as_secs_f32() * 1e3;
            let sizes: Vec<[u32; 2]> = all.iter().flat_map(|l| l.cuts.iter().map(|c| [c.w, c.h])).collect();
            let area: u64 = sizes.iter().map(|s| (s[0] * s[1]) as u64).sum();
            let mut sorted = sizes.clone();
            sorted.sort_by_key(|s| (std::cmp::Reverse(s[1]), std::cmp::Reverse(s[0])));
            let start = std::time::Instant::now();
            let (places, height) = pack(&sizes, ATLAS_W).unwrap();
            let packing = start.elapsed().as_secs_f32() * 1e3;
            if !sizes.is_empty() {
                let cuts: Vec<&Cut> = all.iter().flat_map(|l| &l.cuts).collect();
                let name = dir.iter().nth_back(1).filter(|_| dir.iter().count() > 1).unwrap_or(dir.as_os_str()).to_string_lossy().to_string();
                let (rows, rows_h) = shelf_places(&sizes, ATLAS_W);
                atlas_picture(&format!("out/atlas-{name}-rows.png"), &cuts, &px, &rows, rows_h);
                atlas_picture(&format!("out/atlas-{name}-skyline.png"), &cuts, &px, &places, height);
            }
            println!(
                "{}: {} slices with pixels. Atlas {ATLAS_W} wide: rows in file order {} px, rows sorted by height {} px, skyline {} px, never under {} px. Reading and trimming {read:.1} ms, packing {packing:.2} ms",
                dir.display(),
                sizes.len(),
                shelves(&sizes, ATLAS_W),
                shelves(&sorted, ATLAS_W),
                height,
                area.div_ceil(ATLAS_W as u64),
            );
            let start = std::time::Instant::now();
            let a = load(dir, None).unwrap();
            // the sheets' own sizes, for the rows the flat sprites were packed in before
            let mut sheets = Vec::new();
            if let Ok(text) = files::read_text(&dir.join("sprites/sprites.json")) {
                let json: serde_json::Value = serde_json::from_str(&text).unwrap();
                for s in json["sheets"].as_array().unwrap() {
                    let (_, w, h) = read_png(&dir.join(s["file"].as_str().unwrap())).unwrap();
                    sheets.push([w, h]);
                }
            }
            println!(
                "    load: {:.1} ms; flat sprites: {} sheets in {} x {} px, in rows in file order {} px tall",
                start.elapsed().as_secs_f32() * 1e3,
                a.sprites.sheets.len(),
                a.sprites.atlas_w,
                a.sprites.atlas_h,
                shelves(&sheets, a.sprites.atlas_w)
            );
        }
    }
}
