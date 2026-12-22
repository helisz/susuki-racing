//! A level as a file: where every still object stands, the ground, the wind, and whatever named places and walls a
//! game wants to find in it. `Level::from_scene` takes one out of a scene that code built, `save` and `load` write and
//! read it as JSON, `scene` makes the scene again. A game that loads its levels needs no Rust to change one.
//!
//! ```json
//! { "world": [2400, 2400], "focus": [1200, 1560],
//!   "wind": { "dir": [1, 0.3], "strength": 0.55, "gust_len": 340, "gust_speed": 130 },
//!   "meadow": { "yard": [1200, 760], "yard_r": 160, "swing": 150, "swing_len": 1250, "half": 13 },
//!   "ids": ["shrine@2", "grass"],
//!   "objects": [[0, 1200, 676, 0, 0], [1, 31.5, 40.25, 2.1, 1]],
//!   "tiles": { "sheet": "assets/tiles/ground.png", "tile": 16, "origin": [1104, 900], "rows": [[1, 1, 2], [0, 4099]] },
//!   "marks": { "player": [[1210, 1560]] },
//!   "walls": [{ "pos": [1172, 1040], "r": 5, "z": [0, 80] }] }
//! ```
//!
//! An object is `[index into ids, x, y, turn in radians, paint]`, then if they are not the usual: sway (-1: as the
//! object's kind gives it), px above the ground, scale, phase.
//!
//! `tiles` is the ground's tile layer (`tiles::TileLayer`): a sheet of tiles and rows of cells, 0 for an empty one.

use crate::assets::Assets;
use crate::collide::{Collider, Shape};
use crate::effects::Effects;
use crate::scene::{Light, Meadow, Motion, Object, Scene, Weather, Wind};
use crate::tiles::TileLayer;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

/// Something solid that is no object: the edge of the world, a gatepost. A circle if it has `r`, a box if `half`.
#[derive(Serialize, Deserialize, Clone)]
pub struct Wall {
    pub pos: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r: Option<f32>,
    /// Half the box's width and depth.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub half: Option<[f32; 2]>,
    /// The box's turn: its cos and sin, `[1, 0]` for one that lies along the world's axes.
    #[serde(default = "upright", skip_serializing_if = "is_upright")]
    pub rot: [f32; 2],
    /// Bottom and top, in px above the ground.
    pub z: [f32; 2],
}

fn upright() -> [f32; 2] {
    [1.0, 0.0]
}
fn is_upright(rot: &[f32; 2]) -> bool {
    *rot == [1.0, 0.0]
}
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

impl Wall {
    pub fn of(c: &Collider) -> Wall {
        match c.shape {
            Shape::Circle { r } => Wall { pos: c.pos, r: Some(r), half: None, rot: upright(), z: c.z },
            Shape::Box { half, rot } => Wall { pos: c.pos, r: None, half: Some(half), rot, z: c.z },
        }
    }

    /// `None` for a wall with neither a radius nor a size.
    pub fn collider(&self) -> Option<Collider> {
        let shape = match (self.r, self.half) {
            (Some(r), _) => Shape::Circle { r },
            (None, Some(half)) => Shape::Box { half, rot: self.rot },
            _ => return None,
        };
        Some(Collider { pos: self.pos, shape, z: self.z, tag: usize::MAX })
    }
}

#[derive(Serialize, Deserialize, Default)]
pub struct Level {
    pub world: [f32; 2],
    /// Where a still camera looks, and a following one starts.
    pub focus: [f32; 2],
    #[serde(default)]
    pub wind: Wind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meadow: Option<Meadow>,
    /// The time of day the level starts at, 0..1, and the seconds a whole day takes (0: it stands still).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<f32>,
    #[serde(default)]
    pub day_secs: f32,
    #[serde(default)]
    pub lights: Vec<Light>,
    #[serde(default)]
    pub weather: Weather,
    /// The ground's tile layer: paths, floors and markings from a sheet of tiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tiles: Option<TileLayer>,
    /// `Scene::shadow_edge`: px either side of a ground shadow's edge that are dithered; 0 is a hard edge.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub shadow_edge: f32,
    /// The ids of the objects used; `objects` name them by their place in this list.
    pub ids: Vec<String>,
    pub objects: Vec<Vec<f32>>,
    /// Named places, for the game: where the player starts, where enemies stand, a route.
    #[serde(default)]
    pub marks: BTreeMap<String, Vec<[f32; 2]>>,
    #[serde(default)]
    pub walls: Vec<Wall>,
}

impl Level {
    /// The still objects of a scene, in the order the scene holds them, with its ground and wind. Objects that
    /// move are somebody's to spawn, not part of the level, and are left out.
    pub fn from_scene(scene: &Scene, assets: &Assets) -> Level {
        let mut ids: Vec<String> = Vec::new();
        let mut index: BTreeMap<usize, usize> = BTreeMap::new();
        let mut objects = Vec::new();
        for o in scene.objects.iter().filter(|o| matches!(o.motion, Motion::Still)) {
            let id = *index.entry(o.def).or_insert_with(|| {
                ids.push(assets.defs[o.def].id.clone());
                ids.len() - 1
            });
            let mut entry = vec![id as f32, o.pos[0], o.pos[1], o.turn, o.paint as f32, o.sway.unwrap_or(-1.0), o.alt, o.scale, o.phase];
            // the usual values are left off the end
            for usual in [0.0, 1.0, 0.0, -1.0] {
                if entry.len() > 5 && entry[entry.len() - 1] == usual {
                    entry.pop();
                } else {
                    break;
                }
            }
            objects.push(entry);
        }
        Level {
            world: scene.world,
            focus: scene.focus,
            wind: scene.wind,
            meadow: scene.meadow,
            day: scene.day,
            day_secs: scene.day_secs,
            lights: scene.lights.clone(),
            weather: scene.weather,
            tiles: scene.tiles.as_ref().and_then(TileLayer::of),
            shadow_edge: scene.shadow_edge,
            ids,
            objects,
            marks: BTreeMap::new(),
            walls: Vec::new(),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        // one object to a line: a level can be read, and a change to it shows as the lines that changed
        let text = text.replace("],[", "],\n[").replace("\"objects\":[[", "\"objects\":[\n[");
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn load(path: &Path) -> Result<Level, String> {
        let text = crate::files::read_text(path)?;
        Level::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Level, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    /// The first place of that name.
    pub fn mark(&self, name: &str) -> Option<[f32; 2]> {
        self.marks.get(name).and_then(|m| m.first()).copied()
    }

    /// Every place of that name; none if there is no such name.
    pub fn marked(&self, name: &str) -> &[[f32; 2]] {
        self.marks.get(name).map_or(&[], |m| m.as_slice())
    }

    pub fn colliders(&self) -> Vec<Collider> {
        self.walls.iter().filter_map(Wall::collider).collect()
    }

    /// The scene: every object in its place. An id the assets do not have is an error.
    pub fn scene(&self, assets: &Assets) -> Result<Scene, String> {
        let defs: Vec<usize> = self.ids.iter().map(|id| assets.def(id).ok_or_else(|| format!("the level needs an object called {id}"))).collect::<Result<_, _>>()?;
        let mut objects = Vec::with_capacity(self.objects.len());
        for (n, e) in self.objects.iter().enumerate() {
            if e.len() < 5 {
                return Err(format!("object {n} of the level has {} numbers, it needs at least 5: id, x, y, turn, paint", e.len()));
            }
            let def = *defs.get(e[0] as usize).ok_or_else(|| format!("object {n} of the level names id {}, there are {}", e[0], defs.len()))?;
            let at = |i: usize, usual: f32| e.get(i).copied().unwrap_or(usual);
            objects.push(Object {
                def,
                paint: (e[4].max(0.0) as usize) % assets.defs[def].paints.len().max(1),
                pos: [e[1], e[2]],
                turn: e[3],
                alt: at(6, 0.0),
                phase: at(8, 0.0),
                motion: Motion::Still,
                sway: Some(at(5, -1.0)).filter(|s| *s >= 0.0),
                flash: 0.0,
                solid: None,
                scale: at(7, 1.0),
                ..Object::default()
            });
        }
        let mut scene = Scene::new(objects, self.world, None, Effects::new(&assets.sprites));
        scene.wind = self.wind;
        scene.meadow = self.meadow;
        scene.focus = self.focus;
        (scene.day, scene.day_secs) = (self.day, self.day_secs);
        scene.lights = self.lights.clone();
        scene.weather = self.weather;
        scene.tiles = self.tiles.as_ref().map(TileLayer::map).transpose()?;
        scene.shadow_edge = self.shadow_edge;
        scene.update(0.0);
        Ok(scene)
    }
}
