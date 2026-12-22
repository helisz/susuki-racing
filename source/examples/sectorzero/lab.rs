//! Lab 07 (Containment): the room Sector Zero is fought in.
//!
//! The floor is a tile layer painted by the engine's light pass: dark steel plates, hazard bands, vent grates and
//! room for blood, acid and scorch decals that the game stamps into the same layer as the fight goes on. The walls
//! are solid boxes just inside the world's edge, and the crates and barrels of the room are 24 px props the game
//! places from the lists here.

use std::path::Path;
use susuki::assets::Assets;
use susuki::collide::{Collider, Shape, World};
use susuki::effects::Effects;
use susuki::files;
use susuki::scene::{Scene, Sky};
use susuki::tiles::{Tile, TileMap, TileSheet};

/// The room, in px. 70 x 45 tiles of 16 px.
pub const WORLD: [f32; 2] = [1120.0, 720.0];
/// Where the marine starts.
pub const PLAYER_START: [f32; 2] = [560.0, 404.0];
/// The four vent grates where the aliens come out. Each is a 2 x 2 tile grate on the floor.
pub const VENTS: [[f32; 2]; 4] = [[152.0, 168.0], [968.0, 168.0], [152.0, 552.0], [968.0, 552.0]];
/// Where the wave nests (spawners) stand.
pub const NESTS: [[f32; 2]; 2] = [[300.0, 432.0], [820.0, 352.0]];
/// Supply crates: destructible cover that drops loot.
pub const CRATES: [[f32; 2]; 6] = [[330.0, 286.0], [790.0, 286.0], [330.0, 522.0], [790.0, 522.0], [455.0, 236.0], [665.0, 236.0]];
/// Fuel barrels: destructible and explosive.
pub const BARRELS: [[f32; 2]; 4] = [[244.0, 360.0], [876.0, 360.0], [560.0, 204.0], [560.0, 594.0]];
/// Red emergency lights on the walls, at floor height.
pub const EMERGENCY: [[f32; 2]; 4] = [[34.0, 180.0], [1086.0, 180.0], [34.0, 540.0], [1086.0, 540.0]];
/// Cool ceiling lamps.
pub const LAMPS: [[f32; 2]; 2] = [[300.0, 132.0], [820.0, 588.0]];
/// The lab's night: much darker than the meadow's, so the flashlight and the lamps do the work.
pub const LAB_SKY: Sky = Sky { mul: [0.30, 0.35, 0.46], add: [1.5, 2.5, 8.0], dark: 1.0 };
/// One picture px to the art px (the tile size).
pub const TILE: u32 = 16;

/// The tile sheet, from the game's own folder or from a browser pack's assets folder.
pub fn tile_sheet() -> Result<TileSheet, String> {
    for p in ["examples/sectorzero/assets/tiles/lab.png", "assets/tiles/lab.png"] {
        if files::is_file(Path::new(p)) {
            return TileSheet::load(Path::new(p), TILE);
        }
    }
    TileSheet::load(Path::new("examples/sectorzero/assets/tiles/lab.png"), TILE)
}

/// A tile map of Lab 07: wall ring, hazard bands, vent grates, cable and drain details.
pub fn tile_map() -> Result<TileMap, String> {
    let mut map = TileMap::covering(tile_sheet()?, WORLD);
    let [cols, rows] = map.size();
    for r in 0..rows {
        for c in 0..cols {
            let n = if c == 0 || r == 0 || c == cols - 1 || r == rows - 1 {
                5 // wall
            } else if r == 2 || r == rows - 3 {
                3 // hazard stripes
            } else if (c + r) % 2 == 0 {
                1 // floor A
            } else {
                2 // floor B
            };
            map.set(c, r, Tile::new(n));
        }
    }
    // vents: 2 x 2 grates
    for v in VENTS {
        if let Some([c, r]) = map.cell_at(v) {
            for dr in 0..2 {
                for dc in 0..2 {
                    map.set(c + dc, r + dr, Tile::new(4));
                }
            }
        }
    }
    // a little wear for the first look: a drain and cables, with a few old stains by the vent corners
    for (c, r, t) in [(35, 20, 42), (28, 26, 41), (41, 14, 41), (18, 30, 42), (52, 32, 41)] {
        if map.get(c, r).number() == 1 || map.get(c, r).number() == 2 {
            map.set(c, r, Tile::new(t));
        }
    }
    Ok(map)
}

/// The walls round the room as a collision world: a ring of solid boxes 16 px thick.
pub fn world() -> World {
    let (w, h) = (WORLD[0], WORLD[1]);
    let t = TILE as f32;
    let wall = |pos: [f32; 2], half: [f32; 2], tag: usize| Collider { pos, shape: Shape::Box { half, rot: [1.0, 0.0] }, z: [0.0, 120.0], tag };
    World::new(vec![
        wall([w * 0.5, t * 0.5], [w * 0.5, t * 0.5], 0),
        wall([w * 0.5, h - t * 0.5], [w * 0.5, t * 0.5], 1),
        wall([t * 0.5, h * 0.5], [t * 0.5, h * 0.5], 2),
        wall([w - t * 0.5, h * 0.5], [t * 0.5, h * 0.5], 3),
    ])
}

/// Builds the scene Lab 07: no sprite-stack objects, the tile floor, the lab's dark grade.
pub fn build(assets: &Assets) -> Result<Scene, String> {
    let map = tile_map()?;
    let mut scene = Scene::new(Vec::new(), WORLD, None, Effects::new(&assets.sprites));
    scene.meadow = None;
    scene.streets = None;
    scene.grade = Some(LAB_SKY);
    scene.day = Some(0.04);
    scene.day_secs = 0.0;
    scene.tiles = Some(map);
    scene.focus = PLAYER_START;
    scene.shadow_edge = 1.0;
    scene.share_scenery = false;
    scene.update(0.0);
    Ok(scene)
}
