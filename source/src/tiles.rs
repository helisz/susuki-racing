//! A ground tile layer: roads, paths, floors, markings and decals painted from a sheet of pixel-art tiles.
//!
//! A `TileMap` is a grid of cells laid over the world, each empty or naming one tile of a `TileSheet`, turned by
//! quarter turns or mirrored if wanted. The light pass paints it over the ground it computes (`tiles_over` in
//! light.wgsl), so tiles turn and squash with the camera like the ground, take the time of day, lights, dither, fog
//! and rain, and lie under objects, their shadows and outlines. An empty cell, and a see-through pixel of a tile,
//! shows the ground underneath: a road can cross the meadow.
//!
//! ```no_run
//! # use susuki::tiles::{Tile, TileMap, TileSheet};
//! # fn f(scene: &mut susuki::scene::Scene) -> Result<(), String> {
//! let sheet = TileSheet::load(std::path::Path::new("assets/tiles/ground.png"), 16)?;
//! let mut map = TileMap::covering(sheet, scene.world);
//! map.fill([10, 4], [10, 30], Tile::new(1));                 // a path running south
//! map.set(10, 31, Tile::new(5).turned(1));                   // its end, drawn once and turned
//! scene.tiles = Some(map);
//! # Ok(()) }
//! ```
//!
//! The functions here give the same answers as the shader, so a game can ask what is painted where (`TileMap::at`).

use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// A number no other sheet or state of a map has had: the renderer sends pixels to the GPU again only when it changes.
fn stamp() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// One cell of a map: which tile of the sheet, and how it is turned. The number inside is what a level file holds:
/// 0 for an empty cell, otherwise the tile counted from 1 along the sheet's rows, plus `Tile::TURN` for every quarter
/// turn clockwise, plus `Tile::MIRROR` if it is mirrored.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Tile(pub u16);

impl Tile {
    /// An empty cell: the ground shows.
    pub const NONE: Tile = Tile(0);
    /// The highest tile number.
    pub const MAX: u16 = 4095;
    /// Added once for every quarter turn clockwise.
    pub const TURN: u16 = 4096;
    /// Added for a tile mirrored left to right (before it is turned).
    pub const MIRROR: u16 = 16384;

    /// Tile `number` of the sheet, counted from 1: the top left one is 1, the one to its right 2. 0 is an empty cell.
    pub fn new(number: u16) -> Tile {
        Tile(number.min(Tile::MAX))
    }

    /// The same tile turned `quarters` more quarter turns clockwise, as seen from above with the camera not turned.
    pub fn turned(self, quarters: u8) -> Tile {
        if self.is_none() {
            return self;
        }
        Tile((self.0 & !(3 * Tile::TURN)) | ((self.quarters() + quarters) as u16 & 3) * Tile::TURN)
    }

    /// The same tile mirrored left to right. The mirroring is done to the tile as drawn, before any turn, whichever
    /// was asked for first.
    pub fn mirrored(self) -> Tile {
        if self.is_none() {
            return self;
        }
        Tile(self.0 ^ Tile::MIRROR)
    }

    /// Its number on the sheet, from 1; 0 for an empty cell.
    pub fn number(self) -> u16 {
        self.0 & Tile::MAX
    }
    pub fn is_none(self) -> bool {
        self.number() == 0
    }
    pub fn quarters(self) -> u8 {
        ((self.0 / Tile::TURN) & 3) as u8
    }
    pub fn is_mirrored(self) -> bool {
        self.0 & Tile::MIRROR != 0
    }

    /// The pixel of the tile as drawn on the sheet that shows at `x`, `y` of the cell (both 0 to `size` - 1).
    /// `tiles_over` in light.wgsl does the same sum.
    pub fn source(self, x: u32, y: u32, size: u32) -> (u32, u32) {
        let n = size - 1;
        let (sx, sy) = match self.quarters() {
            0 => (x, y),
            1 => (y, n - x),
            2 => (n - x, n - y),
            _ => (n - y, x),
        };
        (if self.is_mirrored() { n - sx } else { sx }, sy)
    }
}

/// The tiles: one picture cut into squares of `tile` px, with nothing between them. Tile 1 is the top left square,
/// and they count on to the right and then down the rows.
#[derive(Clone)]
pub struct TileSheet {
    /// The file it was read from, as given to `load`; empty for one made in code. A level file names its sheet by this.
    pub name: String,
    tile: u32,
    size: [u32; 2],
    rgba: Vec<u8>,
    id: u64,
}

impl TileSheet {
    /// Reads an 8-bit RGBA PNG through `files`, so it works from a browser build's pack too. `tile` is the px along
    /// one side of a tile; the picture must be a whole number of tiles wide and high.
    pub fn load(path: &Path, tile: u32) -> Result<TileSheet, String> {
        let (rgba, w, h) = crate::assets::read_png(path)?;
        let name = path.to_string_lossy().replace('\\', "/");
        TileSheet::from_rgba(rgba, w, h, tile).map(|s| TileSheet { name: name.clone(), ..s }).map_err(|e| format!("{name}: {e}"))
    }

    /// A sheet from pixels a game drew itself: `w` x `h` px of RGBA, four bytes a pixel, rows from the top.
    pub fn from_rgba(rgba: Vec<u8>, w: u32, h: u32, tile: u32) -> Result<TileSheet, String> {
        if tile == 0 || w == 0 || h == 0 || w % tile != 0 || h % tile != 0 {
            return Err(format!("a tile sheet of {w} x {h} px cannot be cut into tiles of {tile} px"));
        }
        if rgba.len() != (w * h * 4) as usize {
            return Err(format!("a tile sheet of {w} x {h} px needs {} bytes, there are {}", w * h * 4, rgba.len()));
        }
        if (w / tile) * (h / tile) > Tile::MAX as u32 {
            return Err(format!("a tile sheet holds at most {} tiles, this one has {}", Tile::MAX, (w / tile) * (h / tile)));
        }
        Ok(TileSheet { name: String::new(), tile, size: [w, h], rgba, id: stamp() })
    }

    /// Px along one side of a tile.
    pub fn tile(&self) -> u32 {
        self.tile
    }
    /// The picture's width and height in px.
    pub fn size(&self) -> [u32; 2] {
        self.size
    }
    /// Tiles in one row of the sheet.
    pub fn columns(&self) -> u32 {
        self.size[0] / self.tile
    }
    /// Tiles on the sheet: the highest number a `Tile` may have.
    pub fn count(&self) -> u32 {
        self.columns() * (self.size[1] / self.tile)
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// The colour of pixel `x`, `y` of tile `number` as drawn (not turned); `None` for a number the sheet does not have.
    pub fn pixel(&self, number: u16, x: u32, y: u32) -> Option<[u8; 4]> {
        if number == 0 || number as u32 > self.count() || x >= self.tile || y >= self.tile {
            return None;
        }
        let n = number as u32 - 1;
        let (px, py) = (n % self.columns() * self.tile + x, n / self.columns() * self.tile + y);
        let at = ((py * self.size[0] + px) * 4) as usize;
        Some([self.rgba[at], self.rgba[at + 1], self.rgba[at + 2], self.rgba[at + 3]])
    }
}

/// The ground's tile layer: `cols` x `rows` cells of the sheet's tile size, the first with its corner at `origin`.
/// Put one in `Scene::tiles`. Changing a cell sends the map (a few KB) to the GPU again with the next frame; the
/// sheet is sent once.
#[derive(Clone)]
pub struct TileMap {
    origin: [f32; 2],
    cols: u32,
    rows: u32,
    cells: Vec<u16>,
    sheet: TileSheet,
    stamp: u64,
}

impl TileMap {
    /// An empty map of `cols` x `rows` cells whose top left corner is at `origin` in the world (taken to whole px).
    pub fn new(sheet: TileSheet, origin: [f32; 2], cols: u32, rows: u32) -> TileMap {
        let (cols, rows) = (cols.max(1), rows.max(1));
        TileMap { origin: [origin[0].round(), origin[1].round()], cols, rows, cells: vec![0; (cols * rows) as usize], sheet, stamp: stamp() }
    }

    /// An empty map over a whole world of `world` px, from its corner at 0, 0.
    pub fn covering(sheet: TileSheet, world: [f32; 2]) -> TileMap {
        let t = sheet.tile as f32;
        TileMap::new(sheet, [0.0, 0.0], (world[0] / t).ceil() as u32, (world[1] / t).ceil() as u32)
    }

    pub fn origin(&self) -> [f32; 2] {
        self.origin
    }
    /// Cells across and down.
    pub fn size(&self) -> [u32; 2] {
        [self.cols, self.rows]
    }
    pub fn sheet(&self) -> &TileSheet {
        &self.sheet
    }
    /// Px along one side of a cell.
    pub fn tile(&self) -> u32 {
        self.sheet.tile
    }

    /// What is in a cell; `Tile::NONE` outside the map.
    pub fn get(&self, col: u32, row: u32) -> Tile {
        if col >= self.cols || row >= self.rows {
            return Tile::NONE;
        }
        Tile(self.cells[(row * self.cols + col) as usize])
    }

    /// Puts a tile in a cell (`Tile::NONE` empties it). Outside the map nothing happens.
    pub fn set(&mut self, col: u32, row: u32, tile: Tile) {
        if col < self.cols && row < self.rows && self.cells[(row * self.cols + col) as usize] != tile.0 {
            self.cells[(row * self.cols + col) as usize] = tile.0;
            self.stamp = stamp();
        }
    }

    /// Puts the same tile in every cell from `from` to `to` (column, row), both included, in any order.
    pub fn fill(&mut self, from: [u32; 2], to: [u32; 2], tile: Tile) {
        for row in from[1].min(to[1])..=from[1].max(to[1]).min(self.rows - 1) {
            for col in from[0].min(to[0])..=from[0].max(to[0]).min(self.cols - 1) {
                self.set(col, row, tile);
            }
        }
    }

    /// The cell (column, row) a place in the world is in, if it is on the map.
    pub fn cell_at(&self, pos: [f32; 2]) -> Option<[u32; 2]> {
        let t = self.sheet.tile as f32;
        let c = [((pos[0].floor() - self.origin[0]) / t).floor(), ((pos[1].floor() - self.origin[1]) / t).floor()];
        (c[0] >= 0.0 && c[1] >= 0.0 && c[0] < self.cols as f32 && c[1] < self.rows as f32).then_some([c[0] as u32, c[1] as u32])
    }

    /// The middle of a cell in the world.
    pub fn centre(&self, col: u32, row: u32) -> [f32; 2] {
        let t = self.sheet.tile as f32;
        [self.origin[0] + (col as f32 + 0.5) * t, self.origin[1] + (row as f32 + 0.5) * t]
    }

    /// The tile at a place in the world: `Tile::NONE` where the cell is empty or the map does not reach.
    pub fn at(&self, pos: [f32; 2]) -> Tile {
        self.cell_at(pos).map_or(Tile::NONE, |[c, r]| self.get(c, r))
    }

    /// The pixel the tile layer paints at a place in the world, as RGBA; `None` where the ground shows whole (an
    /// empty cell, off the map, or a fully see-through pixel of a tile). The shader paints exactly this.
    pub fn colour_at(&self, pos: [f32; 2]) -> Option<[u8; 4]> {
        let [c, r] = self.cell_at(pos)?;
        let tile = self.get(c, r);
        let t = self.sheet.tile;
        let (lx, ly) = ((pos[0].floor() - self.origin[0]) as u32 - c * t, (pos[1].floor() - self.origin[1]) as u32 - r * t);
        let (sx, sy) = tile.source(lx, ly, t);
        self.sheet.pixel(tile.number(), sx, sy).filter(|p| p[3] > 0)
    }

    /// What `Globals::tiles` and `tiles2` tell the shader about this map.
    pub(crate) fn params(&self) -> [[f32; 4]; 2] {
        [[self.origin[0], self.origin[1], self.sheet.tile as f32, self.sheet.columns() as f32], [self.cols as f32, self.rows as f32, self.sheet.count() as f32, 0.0]]
    }
}

/// A tile map as a level file holds it:
///
/// ```json
/// "tiles": { "sheet": "assets/tiles/ground.png", "tile": 16, "origin": [640, 400],
///            "rows": [[0, 1, 1, 0], [0, 1, 4098, 0]] }
/// ```
///
/// `sheet` is the PNG's path from where the game runs (the repository's root), `rows` the cells from the top, each
/// number as in `Tile`: 0 empty, 1 the sheet's first tile, +4096 for each quarter turn clockwise, +16384 mirrored.
/// Rows may be of different lengths: the short ones end in empty cells.
#[derive(Clone, Serialize, Deserialize)]
pub struct TileLayer {
    pub sheet: String,
    pub tile: u32,
    #[serde(default)]
    pub origin: [f32; 2],
    pub rows: Vec<Vec<u16>>,
}

impl TileLayer {
    /// A map as a level would hold it. `None` if its sheet was made in code and so has no file to name.
    pub fn of(map: &TileMap) -> Option<TileLayer> {
        if map.sheet.name.is_empty() {
            return None;
        }
        let rows = map.cells.chunks(map.cols as usize).map(|r| r.to_vec()).collect();
        Some(TileLayer { sheet: map.sheet.name.clone(), tile: map.sheet.tile, origin: map.origin, rows })
    }

    /// Reads the sheet and builds the map. A cell that names a tile the sheet does not have is an error.
    pub fn map(&self) -> Result<TileMap, String> {
        self.map_on(TileSheet::load(Path::new(&self.sheet), self.tile)?)
    }

    /// The same on a sheet that is already loaded.
    pub fn map_on(&self, sheet: TileSheet) -> Result<TileMap, String> {
        let cols = self.rows.iter().map(|r| r.len()).max().unwrap_or(0) as u32;
        let mut map = TileMap::new(sheet, self.origin, cols, self.rows.len() as u32);
        for (r, row) in self.rows.iter().enumerate() {
            for (c, &cell) in row.iter().enumerate() {
                let tile = Tile(cell);
                if tile.number() as u32 > map.sheet.count() || (tile.is_none() && cell != 0) || cell >= 2 * Tile::MIRROR {
                    return Err(format!("the tile map's row {r}, column {c} is {cell}: {} has tiles 1 to {}", self.sheet, map.sheet.count()));
                }
                map.set(c as u32, r as u32, tile);
            }
        }
        Ok(map)
    }
}

/// The tile layer on the GPU: the map as a texture of cell numbers and the sheet as a texture, in a bind group of
/// their own (group 1 of the light pass), so the pass's other bindings are as they were. With no map both are one
/// empty pixel and `params` is zero, which is how the shader knows to skip them.
pub(crate) struct TileGpu {
    pub layout: wgpu::BindGroupLayout,
    pub bind: wgpu::BindGroup,
    /// `Globals::tiles` and `tiles2` for what is bound now.
    pub params: [[f32; 4]; 2],
    /// The map's stamp and the sheet's id that were asked for last; 0 for none.
    held: (u64, u64),
    /// The sheet on the GPU now and its id; 0 for the one empty pixel.
    sheet: wgpu::TextureView,
    sheet_id: u64,
}

impl TileGpu {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> TileGpu {
        let entry = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("tiles"),
            entries: &[entry(0, wgpu::TextureSampleType::Uint), entry(1, wgpu::TextureSampleType::Float { filterable: false })],
        });
        let (cells, sheet) = Self::nothing(device, queue);
        let bind = Self::bind(device, &layout, &cells, &sheet);
        TileGpu { layout, bind, params: [[0.0; 4]; 2], held: (0, 0), sheet, sheet_id: 0 }
    }

    /// A map and a sheet of one empty pixel each, for when there are no tiles.
    fn nothing(device: &wgpu::Device, queue: &wgpu::Queue) -> (wgpu::TextureView, wgpu::TextureView) {
        (Self::texture(device, queue, "tile map", wgpu::TextureFormat::R16Uint, [1, 1], &[0, 0]), Self::texture(device, queue, "tile sheet", wgpu::TextureFormat::Rgba8Unorm, [1, 1], &[0; 4]))
    }

    /// Lets go of the map and sheet: no tiles are drawn.
    fn clear(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        let (cells, sheet) = Self::nothing(device, queue);
        self.bind = Self::bind(device, &self.layout, &cells, &sheet);
        (self.sheet, self.sheet_id, self.params) = (sheet, 0, [[0.0; 4]; 2]);
    }

    fn texture(device: &wgpu::Device, queue: &wgpu::Queue, label: &str, format: wgpu::TextureFormat, size: [u32; 2], data: &[u8]) -> wgpu::TextureView {
        use wgpu::util::DeviceExt;
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            data,
        );
        texture.create_view(&Default::default())
    }

    fn bind(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, cells: &wgpu::TextureView, sheet: &wgpu::TextureView) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tiles"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(cells) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(sheet) },
            ],
        })
    }

    /// Makes the GPU hold this map (or none). Does nothing when it already does.
    pub fn set(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, max_size: u32, map: Option<&TileMap>) -> Result<(), String> {
        let want = map.map_or((0, 0), |m| (m.stamp, m.sheet.id));
        if want == self.held {
            return Ok(());
        }
        // also after a refusal, so that the reason is given once and not every frame
        self.held = want;
        let Some(map) = map else {
            self.clear(device, queue);
            return Ok(());
        };
        let [w, h] = map.sheet.size;
        if map.cols > max_size || map.rows > max_size || w > max_size || h > max_size {
            self.clear(device, queue);
            return Err(format!("a tile map of {} x {} cells on a sheet of {w} x {h} px: this adapter allows {max_size} either way", map.cols, map.rows));
        }
        if self.sheet_id != map.sheet.id {
            self.sheet = Self::texture(device, queue, "tile sheet", wgpu::TextureFormat::Rgba8Unorm, map.sheet.size, &map.sheet.rgba);
            self.sheet_id = map.sheet.id;
        }
        let cells = Self::texture(device, queue, "tile map", wgpu::TextureFormat::R16Uint, [map.cols, map.rows], bytemuck::cast_slice(&map.cells));
        self.bind = Self::bind(device, &self.layout, &cells, &self.sheet);
        self.params = map.params();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet of two 4 px tiles: in tile 1 every pixel holds its own x and y, tile 2 is see-through but for one pixel.
    fn sheet() -> TileSheet {
        let mut rgba = vec![0u8; 8 * 4 * 4];
        for y in 0..4 {
            for x in 0..4 {
                rgba[(y * 8 + x) * 4..][..4].copy_from_slice(&[x as u8, y as u8, 7, 255]);
            }
        }
        rgba[(8 + 5) * 4..][..4].copy_from_slice(&[200, 100, 50, 255]);
        TileSheet::from_rgba(rgba, 8, 4, 4).unwrap()
    }

    #[test]
    fn a_tile_remembers_its_number_turn_and_mirror() {
        let t = Tile::new(5).turned(3).mirrored().turned(2);
        assert_eq!((t.number(), t.quarters(), t.is_mirrored()), (5, 1, true));
        assert_eq!(t.0, 5 + Tile::TURN + Tile::MIRROR);
        assert_eq!(Tile::NONE.turned(1).mirrored(), Tile::NONE);
        assert_eq!(Tile::new(9999).number(), Tile::MAX);
    }

    /// Clockwise as seen from above: the sheet's top left pixel goes to the cell's top right, then bottom right.
    #[test]
    fn turns_go_clockwise() {
        let t = Tile::new(1);
        assert_eq!(t.source(2, 1, 4), (2, 1));
        assert_eq!(t.turned(1).source(3, 0, 4), (0, 0));
        assert_eq!(t.turned(2).source(3, 3, 4), (0, 0));
        assert_eq!(t.turned(3).source(0, 3, 4), (0, 0));
        assert_eq!(t.mirrored().source(3, 0, 4), (0, 0));
        // mirrored, then turned once: the top left pixel is at the top right of the mirror, and turns to the bottom right
        assert_eq!(t.mirrored().turned(1).source(3, 3, 4), (0, 0));
        // four quarter turns, and two mirrorings, give the tile back
        for (x, y) in [(0, 0), (3, 1), (2, 2)] {
            assert_eq!(t.turned(4).source(x, y, 4), (x, y));
            assert_eq!(t.mirrored().mirrored().source(x, y, 4), (x, y));
        }
        // every turn shows every pixel of the tile once
        for q in 0..4 {
            let mut seen = [false; 16];
            for y in 0..4 {
                for x in 0..4 {
                    let (sx, sy) = t.turned(q).mirrored().source(x, y, 4);
                    seen[(sy * 4 + sx) as usize] = true;
                }
            }
            assert!(seen.iter().all(|s| *s));
        }
    }

    #[test]
    fn a_sheet_must_cut_into_whole_tiles() {
        assert!(TileSheet::from_rgba(vec![0; 10 * 4 * 4], 10, 4, 4).is_err());
        assert!(TileSheet::from_rgba(vec![0; 8 * 4 * 4 - 1], 8, 4, 4).is_err());
        assert!(TileSheet::from_rgba(vec![0; 8 * 4 * 4], 8, 4, 0).is_err());
        let s = sheet();
        assert_eq!((s.columns(), s.count(), s.tile()), (2, 2, 4));
        assert_eq!(s.pixel(1, 3, 2), Some([3, 2, 7, 255]));
        assert_eq!(s.pixel(3, 0, 0), None);
        assert_eq!(s.pixel(0, 0, 0), None);
    }

    #[test]
    fn a_map_is_asked_by_world_position() {
        let mut map = TileMap::new(sheet(), [100.0, 40.0], 3, 2);
        map.set(1, 0, Tile::new(1));
        map.set(2, 1, Tile::new(1).turned(1));
        map.set(0, 1, Tile::new(2));
        map.set(9, 9, Tile::new(1));
        assert_eq!(map.cell_at([104.0, 40.0]), Some([1, 0]));
        assert_eq!(map.cell_at([99.9, 40.0]), None);
        assert_eq!(map.cell_at([111.99, 47.99]), Some([2, 1]));
        assert_eq!(map.cell_at([112.0, 44.0]), None);
        assert_eq!(map.centre(1, 0), [106.0, 42.0]);
        assert_eq!(map.at([105.5, 41.0]), Tile::new(1));
        assert_eq!(map.at([101.0, 41.0]), Tile::NONE);
        // tile 1 as drawn: the pixel holds where it is in the tile
        assert_eq!(map.colour_at([106.2, 43.9]), Some([2, 3, 7, 255]));
        // turned once: the cell's top right pixel is the tile's top left
        assert_eq!(map.colour_at([111.0, 44.0]), Some([0, 0, 7, 255]));
        // tile 2 has one pixel, at 1, 1 of it; the ground shows through the rest, and in an empty cell
        assert_eq!(map.colour_at([101.0, 45.0]), Some([200, 100, 50, 255]));
        assert_eq!(map.colour_at([102.0, 45.0]), None);
        assert_eq!(map.colour_at([101.0, 41.0]), None);
    }

    #[test]
    fn a_change_is_noticed_and_a_repeat_is_not() {
        let mut map = TileMap::covering(sheet(), [10.0, 9.0]);
        assert_eq!(map.size(), [3, 3]);
        let before = map.stamp;
        map.set(0, 0, Tile::NONE);
        assert_eq!(map.stamp, before);
        map.fill([2, 2], [1, 0], Tile::new(2));
        assert_ne!(map.stamp, before);
        assert_eq!(map.cells, vec![0, 2, 2, 0, 2, 2, 0, 2, 2]);
        // a fill that runs off the map stops at its edge
        map.fill([0, 2], [50, 50], Tile::new(1));
        assert_eq!(map.cells, vec![0, 2, 2, 0, 2, 2, 1, 1, 1]);
    }

    #[test]
    fn a_layer_reads_as_json_and_gives_the_same_map_back() {
        let layer: TileLayer = serde_json::from_str(r#"{ "sheet": "x.png", "tile": 4, "origin": [8, 16], "rows": [[0, 1], [4098], []] }"#).unwrap();
        let map = layer.map_on(TileSheet { name: "x.png".to_string(), ..sheet() }).unwrap();
        assert_eq!((map.size(), map.origin()), ([2, 3], [8.0, 16.0]));
        assert_eq!(map.get(0, 1), Tile::new(2).turned(1));
        assert_eq!(map.get(1, 1), Tile::NONE);
        let back = TileLayer::of(&map).unwrap();
        assert_eq!(back.rows, vec![vec![0, 1], vec![4098, 0], vec![0, 0]]);
        assert_eq!((back.sheet.as_str(), back.tile), ("x.png", 4));
        // a sheet drawn in code has no file a level could name
        assert!(TileLayer::of(&TileMap::new(sheet(), [0.0, 0.0], 1, 1)).is_none());
        // tile 3 is not on a sheet of two; nor is a turn of nothing a cell
        let bad = TileLayer { rows: vec![vec![3]], ..layer.clone() };
        assert!(bad.map_on(sheet()).err().unwrap().contains("row 0, column 0 is 3"));
        assert!(TileLayer { rows: vec![vec![4096]], ..layer.clone() }.map_on(sheet()).is_err());
        assert!(TileLayer { rows: vec![vec![32769]], ..layer }.map_on(sheet()).is_err());
    }

    /// The demo level (tools/make-tiles.js) names a sheet that is there and cells the sheet has; a level without
    /// tiles reads as before; and both of this file's settings survive being written out as a level again.
    #[test]
    fn levels_carry_tiles() {
        use crate::level::Level;
        let level = Level::load(Path::new("levels/tiles.json")).unwrap();
        let map = level.tiles.as_ref().expect("levels/tiles.json has tiles").map().unwrap();
        assert_eq!((map.tile(), map.size(), map.sheet().name.as_str()), (16, [30, 19], "assets/tiles/ground.png"));
        // the middle of the crossing, an arrow pointing east on the east path, and meadow beside the north path
        assert_eq!(map.at([472.0, 328.0]), Tile::new(13));
        assert_eq!(map.at(map.centre(24, 10)), Tile::new(6).turned(1));
        assert_eq!(map.at([300.0, 200.0]), Tile::NONE);
        assert!(map.colour_at([472.0, 328.0]).is_some());
        let text = serde_json::to_string(&Level { tiles: TileLayer::of(&map), shadow_edge: 2.0, ..Level::default() }).unwrap();
        let again = Level::parse(&text).unwrap();
        assert_eq!(again.shadow_edge, 2.0);
        assert_eq!(again.tiles.unwrap().rows, level.tiles.unwrap().rows);

        let plain = Level::load(Path::new("levels/field.json")).unwrap();
        assert!(plain.tiles.is_none() && plain.shadow_edge == 0.0);
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("tiles") && !text.contains("shadow_edge"));
    }

    /// Needs a GPU: `cargo test --release -- --ignored shader`. Draws a map holding a tile in all eight turns and
    /// mirrorings, and a half see-through one, over flat ground, and compares every pixel of the picture with
    /// `TileMap::colour_at`. Then takes the map away again and expects bare ground.
    #[test]
    #[ignore]
    fn the_shader_paints_what_colour_at_says() {
        use crate::scene::{Camera, Scene};
        let assets = crate::assets::load(Path::new("assets"), None).unwrap();
        let mut renderer = crate::app::headless(&assets, (48, 32)).unwrap();
        let mut sheet = sheet();
        sheet.rgba[(2 * 8 + 6) * 4..][..4].copy_from_slice(&[255, 255, 255, 128]);
        let mut map = TileMap::new(sheet, [5.0, 3.0], 9, 2);
        for q in 0..4 {
            map.set(q, 0, Tile::new(1).turned(q as u8));
            map.set(q + 4, 1, Tile::new(1).turned(q as u8).mirrored());
        }
        map.set(8, 0, Tile::new(2));
        let mut scene = Scene::new(Vec::new(), [48.0, 32.0], None, Default::default());
        scene.tiles = Some(map);
        let cam = Camera { center: [24.0, 16.0], angle: 0.0, view: [48.0, 32.0], squash: 1.0, shake: [0.0, 0.0] };
        let bg = assets.background;
        for with in [true, false] {
            let map = scene.tiles.as_ref().filter(|_| with);
            renderer.set_tiles(map).unwrap();
            renderer.draw(&crate::app::globals(&assets, &scene, &cam, false, false), &[], &[], &[], None);
            let got = renderer.read_picture();
            let mut painted = 0;
            for y in 0..32 {
                for x in 0..48 {
                    let want = match map.and_then(|m| m.colour_at([x as f32, y as f32])) {
                        Some([r, g, b, 255]) => [r, g, b],
                        Some([r, g, b, a]) => [0, 1, 2].map(|k| ([r, g, b][k] as f32 * a as f32 / 255.0 + bg[k] as f32 * (1.0 - a as f32 / 255.0) + 0.5) as u8),
                        None => bg,
                    };
                    painted += (want != bg) as usize;
                    let at = (y * 48 + x) * 4;
                    assert!((0..3).all(|k| got[at + k].abs_diff(want[k]) <= 1), "pixel {x}, {y} is {:?}, expected {want:?} (tiles: {with})", &got[at..at + 3]);
                }
            }
            assert_eq!(painted, if with { 8 * 16 + 2 } else { 0 });
        }
        // A map that is refused (here: the adapter is said to take 4 px textures) draws no tiles. When it is taken
        // after all, the sheet is on the GPU again; and a cell naming a tile the sheet does not have shows the ground.
        let picture = |renderer: &mut crate::render::Renderer, scene: &Scene| {
            renderer.draw(&crate::app::globals(&assets, scene, &cam, false, false), &[], &[], &[], None);
            let got = renderer.read_picture();
            (0..48 * 32).filter(|n| got[n * 4..n * 4 + 3] != bg).count()
        };
        let real = std::mem::replace(&mut renderer.max_size, 4);
        assert!(renderer.set_tiles(scene.tiles.as_ref()).is_err());
        assert!(renderer.set_tiles(scene.tiles.as_ref()).is_ok(), "the reason is given once");
        assert_eq!(picture(&mut renderer, &scene), 0);
        renderer.max_size = real;
        scene.tiles.as_mut().unwrap().set(8, 1, Tile::new(3));
        renderer.set_tiles(scene.tiles.as_ref()).unwrap();
        assert_eq!(picture(&mut renderer, &scene), 8 * 16 + 2);
    }

    /// Needs a GPU: `cargo test --release -- --ignored shadow`. Something flies over a floor of painted lines.
    /// Under its shadow a painted pixel is the paint, darkened by the shadow's share, and not one flat dark: the
    /// marking stays readable. With `Scene::shadow_edge` the shadow is about as large, its edge is different, and
    /// every pixel is still either lit ground or shadowed ground, never something between: a dither, not a blur.
    #[test]
    #[ignore]
    fn a_shadow_keeps_the_marking_under_it() {
        use crate::scene::{Camera, Motion, Object, Options, Scene};
        let assets = crate::assets::load(Path::new("assets"), None).unwrap();
        let mut renderer = crate::app::headless(&assets, (160, 160)).unwrap();
        let mut map = TileMap::covering(TileSheet::load(Path::new("assets/tiles/ground.png"), 16).unwrap(), [160.0, 160.0]);
        map.fill([0, 0], [9, 9], Tile::new(13));
        let flyer = Object { def: assets.def("gunship").unwrap(), paint: 0, pos: [70.0, 60.0], turn: 0.5, alt: 84.0, phase: 0.0, motion: Motion::Still, sway: None, flash: 0.0, solid: None, scale: 1.0, ..Object::default() };
        let mut scene = Scene::new(Vec::new(), [160.0, 160.0], None, Default::default());
        scene.tiles = Some(map);
        let cam = Camera { center: [80.0, 80.0], angle: 0.0, view: [160.0, 160.0], squash: 1.0, shake: [0.0, 0.0] };
        let mut draw = |scene: &Scene| {
            let mut instances = Vec::new();
            scene.emit(&assets, &cam, &Options { spacing: 1.0, top_first: true }, &mut instances);
            renderer.set_tiles(scene.tiles.as_ref()).unwrap();
            renderer.draw(&crate::app::globals(&assets, scene, &cam, false, false), &instances, &[], &[], None);
            renderer.read_picture()
        };
        let ground = draw(&scene);
        scene.objects.push(flyer);
        let hard = draw(&scene);
        scene.shadow_edge = 2.0;
        let soft = draw(&scene);

        let rgb = |p: &[u8], n: usize| [p[n * 4], p[n * 4 + 1], p[n * 4 + 2]];
        let shaded = |c: [u8; 3]| c.map(|v| (v as f32 * (1.0 - 120.0 / 255.0) + 0.5) as u8);
        let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|k| a[k].abs_diff(b[k]) <= 1);
        let paint = [226, 220, 196];
        let (mut in_hard, mut in_soft, mut paint_in_shadow, mut moved) = (0, 0, 0, 0);
        for n in 0..160 * 160 {
            let (g, h, s) = (rgb(&ground, n), rgb(&hard, n), rgb(&soft, n));
            let (dark_h, dark_s) = (h != g && near(h, shaded(g)), s != g && near(s, shaded(g)));
            in_hard += dark_h as usize;
            in_soft += dark_s as usize;
            paint_in_shadow += (dark_h && g == paint) as usize;
            if h != s {
                moved += 1;
                assert!((h == g || dark_h) && (s == g || dark_s), "pixel {n} is {h:?} with a hard edge and {s:?} with a soft one, on ground {g:?}");
            }
        }
        assert!(in_hard > 800, "the shadow has {in_hard} px");
        assert!(paint_in_shadow > 60, "{paint_in_shadow} px of paint show through the shadow");
        assert!(moved > 40 && in_soft.abs_diff(in_hard) < in_hard / 5, "{moved} px changed; the shadow has {in_hard} px with a hard edge and {in_soft} with a soft one");
    }

    #[test]
    fn the_shadow_edge_flag_is_read() {
        let args = |list: &str| crate::app::parse(list.split_whitespace().map(str::to_string), "");
        assert_eq!(args("--bench").unwrap().shadow_edge, None);
        assert_eq!(args("--shadow-edge 2").unwrap().shadow_edge, Some(2.0));
        assert_eq!(args("--shadow-edge 9").unwrap().shadow_edge, Some(3.0));
        assert!(args("--shadow-edge soft").is_err());
    }
}
