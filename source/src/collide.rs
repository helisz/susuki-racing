//! Collisions on the ground plane.
//!
//! Everything here is flat: a shape is a circle or a turned box on the ground, plus the range of heights it fills,
//! so a gunship flying at 84 px does not stop somebody walking under it. There is no physics, only the questions a
//! game asks: "where does this circle end up if it tries to move there" (`World::move_circle`, which slides along
//! what it meets), "push these characters apart" (`separate`) and "what does this sword swing reach" (`Arc`).
//!
//! The static shapes of a scene come from each object's `solid` (objects.json), turned with the object. A uniform
//! `Grid` finds the few shapes near a point, so a world of ten thousand objects costs the same as a small one.

use crate::assets::{Assets, Solid};
use crate::scene::{Motion, Scene};

type V = [f32; 2];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: V, s: f32) -> V {
    [a[0] * s, a[1] * s]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}

/// Do two ranges of height share any?
pub fn overlap(a: [f32; 2], b: [f32; 2]) -> bool {
    a[0] < b[1] && b[0] < a[1]
}

/// An overlap smaller than this counts as touching.
const SKIN: f32 = 1e-3;

#[derive(Clone, Copy)]
pub enum Shape {
    Circle { r: f32 },
    /// Half its width and depth, and the cos and sin of its turn (an object's `turn`: local x, y land on the world's
    /// `x cos - y sin, x sin + y cos`, as its slices do).
    Box { half: V, rot: V },
}

/// One static shape.
#[derive(Clone, Copy)]
pub struct Collider {
    pub pos: V,
    pub shape: Shape,
    /// Bottom and top, in px above the ground.
    pub z: [f32; 2],
    /// Whatever the maker wants to find again: `World::from_scene` stores the object's index.
    pub tag: usize,
}

impl Collider {
    /// An object's `solid` standing at `pos`, turned by `turn` radians and `scale` times its size.
    pub fn new(solid: Solid, pos: V, turn: f32, scale: f32, z: [f32; 2], tag: usize) -> Collider {
        let shape = match solid {
            Solid::Round(r) => Shape::Circle { r: r * scale },
            Solid::Box(half) => Shape::Box { half: mul(half, scale), rot: [turn.cos(), turn.sin()] },
        };
        Collider { pos, shape, z, tag }
    }

    /// Smallest upright rectangle round it: min x, min y, max x, max y.
    fn bounds(&self) -> [f32; 4] {
        let (ex, ey) = match self.shape {
            Shape::Circle { r } => (r, r),
            Shape::Box { half, rot } => ((half[0] * rot[0]).abs() + (half[1] * rot[1]).abs(), (half[0] * rot[1]).abs() + (half[1] * rot[0]).abs()),
        };
        [self.pos[0] - ex, self.pos[1] - ey, self.pos[0] + ex, self.pos[1] + ey]
    }

    /// The way out for a point at `p` (length 1, pointing away from the shape) and how far `p` is from the
    /// surface: negative when it is inside.
    fn nearest(&self, p: V) -> (V, f32) {
        let d = sub(p, self.pos);
        match self.shape {
            Shape::Circle { r } => {
                let l = len(d);
                (if l > 1e-6 { mul(d, 1.0 / l) } else { [1.0, 0.0] }, l - r)
            }
            Shape::Box { half, rot: [c, s] } => {
                // into the box's own axes, where it is upright
                let q = [d[0] * c + d[1] * s, -d[0] * s + d[1] * c];
                let near = [q[0].clamp(-half[0], half[0]), q[1].clamp(-half[1], half[1])];
                let out = sub(q, near);
                let l = len(out);
                let (n, dist) = if l > 1e-6 {
                    (mul(out, 1.0 / l), l)
                } else {
                    // inside: leave by the nearest face
                    let (ex, ey) = (half[0] - q[0].abs(), half[1] - q[1].abs());
                    if ex < ey { ([q[0].signum(), 0.0], -ex) } else { ([0.0, q[1].signum()], -ey) }
                };
                ([n[0] * c - n[1] * s, n[0] * s + n[1] * c], dist)
            }
        }
    }

    /// Px between the shape and a point; negative inside it.
    pub fn distance(&self, p: V) -> f32 {
        self.nearest(p).1
    }

    /// A circle of radius `r` at `p` that is in the shape: the direction to push it and how far. `None` when clear.
    pub fn push(&self, p: V, r: f32) -> Option<(V, f32)> {
        let (n, dist) = self.nearest(p);
        (dist < r).then_some((n, r - dist))
    }
}

/// A uniform grid over a set of rectangles: every cell lists the rectangles that touch it.
pub struct Grid {
    cell: f32,
    min: V,
    cols: usize,
    rows: usize,
    /// For cell n, its items are `items[start[n]..start[n + 1]]`.
    start: Vec<u32>,
    items: Vec<u32>,
}

impl Grid {
    /// `boxes` are min x, min y, max x, max y; an item is known by its index in the list. `cell` is the size of a
    /// cell in px: about the size of the things, or of the questions asked.
    pub fn new(cell: f32, boxes: &[[f32; 4]]) -> Grid {
        let (mut lo, mut hi) = ([0f32; 2], [0f32; 2]);
        for (n, b) in boxes.iter().enumerate() {
            if n == 0 {
                (lo, hi) = ([b[0], b[1]], [b[2], b[3]]);
            }
            lo = [lo[0].min(b[0]), lo[1].min(b[1])];
            hi = [hi[0].max(b[2]), hi[1].max(b[3])];
        }
        // a world far bigger than its things gets bigger cells rather than millions of empty ones
        let mut cell = cell.max(1.0);
        let (cols, rows) = loop {
            let size = (((hi[0] - lo[0]) / cell) as usize + 1, ((hi[1] - lo[1]) / cell) as usize + 1);
            if size.0 * size.1 <= 1 << 20 {
                break size;
            }
            cell *= 2.0;
        };
        let mut grid = Grid { cell, min: lo, cols, rows, start: Vec::new(), items: Vec::new() };
        // count, turn the counts into where each cell starts, then fill
        let mut start = vec![0u32; cols * rows + 1];
        for b in boxes {
            grid.cells(*b, |c| start[c + 1] += 1);
        }
        for c in 0..cols * rows {
            start[c + 1] += start[c];
        }
        let mut next = start.clone();
        let mut items = vec![0u32; start[cols * rows] as usize];
        for (n, b) in boxes.iter().enumerate() {
            grid.cells(*b, |c| {
                items[next[c] as usize] = n as u32;
                next[c] += 1;
            });
        }
        (grid.start, grid.items) = (start, items);
        grid
    }

    fn cells(&self, b: [f32; 4], mut f: impl FnMut(usize)) {
        let at = |v: f32, min: f32| ((v - min) / self.cell).floor();
        let (x0, y0, x1, y1) = (at(b[0], self.min[0]), at(b[1], self.min[1]), at(b[2], self.min[0]), at(b[3], self.min[1]));
        if x1 < 0.0 || y1 < 0.0 || x0 >= self.cols as f32 || y0 >= self.rows as f32 {
            return;
        }
        let (x0, x1) = (x0.max(0.0) as usize, (x1 as usize).min(self.cols - 1));
        let (y0, y1) = (y0.max(0.0) as usize, (y1 as usize).min(self.rows - 1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                f(y * self.cols + x);
            }
        }
    }

    /// Calls `f` with every item whose cells the rectangle touches. An item that lies over several of those cells
    /// is given once for each, and an item given need not touch the rectangle itself: test it.
    pub fn each(&self, b: [f32; 4], mut f: impl FnMut(usize)) {
        self.cells(b, |c| {
            for &i in &self.items[self.start[c] as usize..self.start[c + 1] as usize] {
                f(i as usize);
            }
        });
    }
}

/// Where a moved circle ended up.
pub struct Moved {
    pub pos: V,
    /// The way out of the last shape it ran into (length 1), if it ran into any.
    pub hit: Option<V>,
}

/// The static shapes of a scene.
pub struct World {
    pub colliders: Vec<Collider>,
    grid: Grid,
}

impl World {
    pub fn new(colliders: Vec<Collider>) -> World {
        let boxes: Vec<[f32; 4]> = colliders.iter().map(Collider::bounds).collect();
        World { grid: Grid::new(48.0, &boxes), colliders }
    }

    /// A shape for every object that stands still and is solid: its own `solid` if it has one, otherwise its
    /// kind's (objects.json). It fills the heights from the object's altitude to its top slice. `spacing` is the
    /// px between slices, as in `scene::Options`.
    pub fn from_scene(assets: &Assets, scene: &Scene, spacing: f32) -> World {
        let mut colliders = Vec::new();
        for (n, o) in scene.objects.iter().enumerate() {
            let def = &assets.defs[o.def];
            let Some(solid) = o.solid.or(def.solid) else { continue };
            if matches!(o.motion, Motion::Still) {
                colliders.push(Collider::new(solid, o.pos, o.turn, o.scale, [o.alt, o.alt + def.top as f32 * spacing * o.scale], n));
            }
        }
        World::new(colliders)
    }

    /// Runs `f` on every shape that could touch a circle at `p` in the heights `z`.
    fn near(&self, p: V, r: f32, z: [f32; 2], mut f: impl FnMut(&Collider)) {
        self.grid.each([p[0] - r, p[1] - r, p[0] + r, p[1] + r], |i| {
            if overlap(self.colliders[i].z, z) {
                f(&self.colliders[i]);
            }
        });
    }

    /// How deep, in px, a circle is in the shape it is furthest into; 0 when it is clear of them all.
    pub fn depth(&self, p: V, r: f32, z: [f32; 2]) -> f32 {
        let mut worst = 0f32;
        self.near(p, r, z, |c| worst = worst.max(r - c.distance(p)));
        worst
    }

    /// Pushes a circle out of whatever it is in. Gives the place, the last way it was pushed, and whether it
    /// ended up clear (it may not, squeezed between shapes with no room).
    fn settle(&self, mut p: V, r: f32, z: [f32; 2]) -> (V, Option<V>, bool) {
        let mut hit = None;
        for _ in 0..8 {
            let (mut q, mut worst) = (p, 0f32);
            self.near(p, r, z, |c| {
                if let Some((n, d)) = c.push(q, r) {
                    q = add(q, mul(n, d));
                    hit = Some(n);
                    worst = worst.max(d);
                }
            });
            p = q;
            if worst <= SKIN {
                return (p, hit, true);
            }
        }
        (p, hit, self.depth(p, r, z) <= SKIN * 4.0)
    }

    /// The nearest clear place for a circle at `p`; `p` itself when it is clear or there is no way out.
    pub fn push_out(&self, p: V, r: f32, z: [f32; 2]) -> V {
        let (q, _, clear) = self.settle(p, r, z);
        if clear { q } else { p }
    }

    /// Moves a circle by `delta`, sliding along whatever it meets. It cannot jump through a shape however fast it
    /// goes: the move is taken in steps of half the radius, and after each one the circle is pushed back out, which
    /// leaves the part of the step along the wall. A move of more than 128 radii is cut short there.
    pub fn move_circle(&self, pos: V, delta: V, r: f32, z: [f32; 2]) -> Moved {
        let stride = (r * 0.5).max(0.25);
        let steps = ((len(delta) / stride).ceil() as usize).clamp(1, 256);
        let mut step = mul(delta, 1.0 / steps as f32);
        if len(step) > stride {
            step = mul(step, stride / len(step));
        }
        let (mut p, mut hit, _) = self.settle(pos, r, z);
        for _ in 0..steps {
            let (q, n, clear) = self.settle(add(p, step), r, z);
            if !clear {
                // a dead end: stay at the last good place
                hit = n.or(hit);
                break;
            }
            p = q;
            hit = n.or(hit);
        }
        Moved { pos: p, hit }
    }

    /// The shapes (indices into `colliders`) a swing reaches.
    pub fn arc_hits(&self, arc: &Arc) -> Vec<usize> {
        let mut found = Vec::new();
        let (o, r) = (arc.origin, arc.reach);
        self.grid.each([o[0] - r, o[1] - r, o[0] + r, o[1] + r], |i| {
            let c = &self.colliders[i];
            if overlap(c.z, arc.z) && !found.contains(&i) && arc.hits(c) {
                found.push(i);
            }
        });
        found
    }
}

/// A character, or anything else round that moves.
#[derive(Clone, Copy)]
pub struct Circle {
    pub pos: V,
    pub r: f32,
    pub z: [f32; 2],
}

/// Pushes overlapping circles apart, each pair by half the overlap either way. One pass: a crowd pressed together
/// settles over a few calls. Returns how many pairs were touching.
pub fn separate(circles: &mut [Circle]) -> usize {
    // parts circles i and j if they overlap; true if they did
    fn part(circles: &mut [Circle], i: usize, j: usize) -> bool {
        if !overlap(circles[i].z, circles[j].z) {
            return false;
        }
        let d = sub(circles[j].pos, circles[i].pos);
        let (l, both) = (len(d), circles[i].r + circles[j].r);
        if l >= both {
            return false;
        }
        // two on the very same spot have no direction to part in: give them one that depends on who they are
        let n = if l > 1e-4 { mul(d, 1.0 / l) } else { [(i as f32 * 2.4).cos(), (i as f32 * 2.4).sin()] };
        let half = (both - l) * 0.5;
        circles[i].pos = sub(circles[i].pos, mul(n, half));
        circles[j].pos = add(circles[j].pos, mul(n, half));
        true
    }
    let mut pairs = 0;
    // a handful (every fight so far): try every pair, which needs no grid and so no memory
    if circles.len() <= 24 {
        for i in 0..circles.len() {
            for j in i + 1..circles.len() {
                pairs += part(circles, i, j) as usize;
            }
        }
        return pairs;
    }
    let boxes: Vec<[f32; 4]> = circles.iter().map(|c| [c.pos[0] - c.r, c.pos[1] - c.r, c.pos[0] + c.r, c.pos[1] + c.r]).collect();
    let grid = Grid::new(32.0, &boxes);
    for (i, b) in boxes.iter().enumerate() {
        grid.each(*b, |j| {
            if j > i {
                pairs += part(circles, i, j) as usize;
            }
        });
    }
    pairs
}

/// The ground a sword swing covers: a slice of a disc.
pub struct Arc {
    pub origin: V,
    /// The way the swing points, length 1.
    pub dir: V,
    pub reach: f32,
    /// Radians either side of `dir`; at most half a turn in all (PI / 2) for boxes to be judged right.
    pub half_angle: f32,
    pub z: [f32; 2],
}

/// Px from a point to the line from `a` to `b`.
fn to_segment(p: V, a: V, b: V) -> f32 {
    let ab = sub(b, a);
    let t = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    len(sub(p, add(a, mul(ab, t))))
}

impl Arc {
    /// The far ends of its two straight edges.
    fn tips(&self) -> [V; 2] {
        let (c, s) = (self.half_angle.cos(), self.half_angle.sin());
        let d = self.dir;
        [
            add(self.origin, mul([d[0] * c - d[1] * s, d[0] * s + d[1] * c], self.reach)),
            add(self.origin, mul([d[0] * c + d[1] * s, -d[0] * s + d[1] * c], self.reach)),
        ]
    }

    /// Is the direction to `p` between the two edges?
    fn in_angle(&self, p: V) -> bool {
        let d = sub(p, self.origin);
        dot(d, self.dir) >= len(d) * self.half_angle.cos() - 1e-6
    }

    fn contains(&self, p: V) -> bool {
        len(sub(p, self.origin)) <= self.reach && self.in_angle(p)
    }

    /// Does it touch a circle of radius `r` at `c`? Exact: the circle may be reached past the tip or round an edge.
    pub fn hits_circle(&self, c: V, r: f32) -> bool {
        if self.in_angle(c) {
            return len(sub(c, self.origin)) <= self.reach + r;
        }
        self.tips().iter().any(|&tip| to_segment(c, self.origin, tip) <= r)
    }

    /// Does it touch a static shape? (Heights are not looked at here.)
    pub fn hits(&self, col: &Collider) -> bool {
        let (half, [c, s]) = match col.shape {
            Shape::Circle { r } => return self.hits_circle(col.pos, r),
            Shape::Box { half, rot } => (half, rot),
        };
        // the swing in the box's own axes, where the box is upright and centred
        let turn = |v: V| [v[0] * c + v[1] * s, -v[0] * s + v[1] * c];
        let arc = Arc { origin: turn(sub(self.origin, col.pos)), dir: turn(self.dir), ..*self };
        let inside = |p: V| p[0].abs() <= half[0] && p[1].abs() <= half[1];
        if inside(arc.origin) {
            return true;
        }
        let corners = [[-half[0], -half[1]], [half[0], -half[1]], [half[0], half[1]], [-half[0], half[1]]];
        for k in 0..4 {
            // a corner in the swing, or the point of a side nearest the swinger: that covers a side crossing the
            // curved end as well
            let (a, b) = (corners[k], corners[(k + 1) % 4]);
            let ab = sub(b, a);
            let t = (dot(sub(arc.origin, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
            if arc.contains(a) || arc.contains(add(a, mul(ab, t))) {
                return true;
            }
        }
        // or a straight edge of the swing passing through the box
        arc.tips().iter().any(|&tip| {
            let d = sub(tip, arc.origin);
            let (mut t0, mut t1) = (0f32, 1f32);
            for axis in 0..2 {
                if d[axis].abs() < 1e-9 {
                    if arc.origin[axis].abs() > half[axis] {
                        return false;
                    }
                    continue;
                }
                let (a, b) = ((-half[axis] - arc.origin[axis]) / d[axis], (half[axis] - arc.origin[axis]) / d[axis]);
                t0 = t0.max(a.min(b));
                t1 = t1.min(a.max(b));
            }
            t0 <= t1
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    const LOW: [f32; 2] = [0.0, 30.0];

    fn wall(pos: V, half: V, turn: f32) -> Collider {
        Collider::new(Solid::Box(half), pos, turn, 1.0, [0.0, 50.0], 0)
    }
    fn post(pos: V, r: f32) -> Collider {
        Collider::new(Solid::Round(r), pos, 0.0, 1.0, [0.0, 50.0], 0)
    }
    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn circle_is_pushed_out_of_a_circle() {
        let c = post([10.0, 0.0], 4.0);
        let (n, d) = c.push([4.0, 0.0], 5.0).unwrap();
        assert!(close(n[0], -1.0) && close(n[1], 0.0) && close(d, 3.0));
        assert!(c.push([0.0, 0.0], 5.0).is_none());
        assert!(close(c.distance([10.0, 9.0]), 5.0));
        assert!(close(c.distance([10.0, 1.0]), -3.0));
    }

    #[test]
    fn circle_is_pushed_out_of_a_box() {
        let b = wall([0.0, 0.0], [10.0, 4.0], 0.0);
        // from a side, from a corner, and from inside by the nearest face
        let (n, d) = b.push([0.0, 7.0], 5.0).unwrap();
        assert!(close(n[1], 1.0) && close(d, 2.0));
        let (n, d) = b.push([13.0, 8.0], 6.0).unwrap();
        assert!(close(n[0], 0.6) && close(n[1], 0.8) && close(d, 1.0));
        let (n, d) = b.push([9.0, 0.0], 2.0).unwrap();
        assert!(close(n[0], 1.0) && close(d, 3.0));
        assert!(b.push([0.0, 9.5], 5.0).is_none());
    }

    #[test]
    fn box_turns_with_its_object() {
        // a fence 32 long and 4 deep, turned a quarter: now long in y
        let b = wall([0.0, 0.0], [16.0, 2.0], PI / 2.0);
        assert!(b.push([0.0, 14.0], 1.0).is_some());
        assert!(b.push([14.0, 0.0], 1.0).is_none());
        let bounds = b.bounds();
        assert!(close(bounds[0], -2.0) && close(bounds[3], 16.0));
        // turned an eighth: the long way runs along (1, 1)
        let b = wall([0.0, 0.0], [16.0, 2.0], PI / 4.0);
        assert!(b.push([10.0, 10.0], 1.0).is_some());
        assert!(b.push([10.0, -10.0], 1.0).is_none());
        let (n, _) = b.push([-2.0, 2.0], 1.0).unwrap();
        assert!(close(n[0], -0.7071) && close(n[1], 0.7071));
        // and scale grows it
        let big = Collider::new(Solid::Round(3.0), [0.0, 0.0], 0.0, 2.0, LOW, 0);
        assert!(close(big.distance([10.0, 0.0]), 4.0));
    }

    #[test]
    fn grid_finds_what_is_near_and_only_that() {
        let boxes: Vec<[f32; 4]> = (0..100).map(|n| [(n % 10) as f32 * 50.0, (n / 10) as f32 * 50.0]).map(|p| [p[0], p[1], p[0] + 10.0, p[1] + 10.0]).collect();
        let grid = Grid::new(32.0, &boxes);
        let mut found = Vec::new();
        grid.each([95.0, 95.0, 160.0, 105.0], |i| found.push(i));
        found.sort();
        found.dedup();
        assert!(found.contains(&22) && found.contains(&23));
        assert!(found.len() <= 12, "{found:?}");
        assert!(!found.contains(&99) && !found.contains(&0));
        // outside the grid altogether, and an empty grid
        let mut none = 0;
        grid.each([-500.0, -500.0, -400.0, -400.0], |_| none += 1);
        Grid::new(32.0, &[]).each([0.0, 0.0, 10.0, 10.0], |_| none += 1);
        assert_eq!(none, 0);
        // one big item lies in many cells and is found from any of them
        let grid = Grid::new(16.0, &[[0.0, 0.0, 100.0, 100.0]]);
        let mut times = 0;
        grid.each([90.0, 90.0, 91.0, 91.0], |_| times += 1);
        assert_eq!(times, 1);
    }

    #[test]
    fn moving_circle_stops_at_a_wall_and_slides() {
        let world = World::new(vec![wall([0.0, 0.0], [100.0, 5.0], 0.0)]);
        // straight in from below (y grows downward: the wall's lower face is y = 5)
        let m = world.move_circle([0.0, 30.0], [0.0, -40.0], 4.0, LOW);
        assert!(close(m.pos[1], 9.0) && close(m.pos[0], 0.0), "{:?}", m.pos);
        assert!(close(m.hit.unwrap()[1], 1.0));
        // at a slant: stopped in y, the x part of the move is kept
        let m = world.move_circle([0.0, 12.0], [30.0, -30.0], 4.0, LOW);
        assert!(close(m.pos[1], 9.0) && m.pos[0] > 29.0 && m.pos[0] < 30.01, "{:?}", m.pos);
        // nothing in the way
        let m = world.move_circle([0.0, 30.0], [10.0, 5.0], 4.0, LOW);
        assert!(close(m.pos[0], 10.0) && close(m.pos[1], 35.0) && m.hit.is_none());
        assert_eq!(world.depth(m.pos, 4.0, LOW), 0.0);
    }

    #[test]
    fn nothing_tunnels_however_fast() {
        // a wall 1 px thick, a turned one, and a row of thin posts
        let world = World::new(vec![wall([0.0, 0.0], [200.0, 0.5], 0.0)]);
        for speed in [20.0, 80.0, 500.0, 5000.0] {
            let m = world.move_circle([3.0, 20.0], [1.0, -speed], 5.0, LOW);
            assert!(m.pos[1] >= 5.5 - 1e-2, "at {speed}: {:?}", m.pos);
            assert!(world.depth(m.pos, 5.0, LOW) < 1e-2);
        }
        let world = World::new(vec![wall([0.0, 0.0], [200.0, 1.0], PI / 4.0)]);
        let m = world.move_circle([-30.0, 30.0], [400.0, -400.0], 5.0, LOW);
        // still on the side it started on: (-1, 1) is that side's way out
        assert!(-m.pos[0] + m.pos[1] > 0.0, "{:?}", m.pos);
        let posts: Vec<Collider> = (-10..=10).map(|n| post([n as f32 * 8.0, 0.0], 1.0)).collect();
        let world = World::new(posts);
        let m = world.move_circle([1.0, 30.0], [3.0, -300.0], 5.0, LOW);
        assert!(m.pos[1] > 0.0 && world.depth(m.pos, 5.0, LOW) < 1e-2, "{:?}", m.pos);
    }

    #[test]
    fn a_corner_holds_a_circle_without_overlap() {
        // two walls meeting in a V that narrows upward: pushed in hard, the circle wedges and overlaps neither
        let world = World::new(vec![wall([-20.0, 0.0], [80.0, 2.0], 1.0), wall([20.0, 0.0], [80.0, 2.0], -1.0)]);
        let m = world.move_circle([0.0, 60.0], [0.0, -300.0], 5.0, LOW);
        assert!(world.depth(m.pos, 5.0, LOW) < 1e-2, "{:?} is {} deep", m.pos, world.depth(m.pos, 5.0, LOW));
        assert!(m.pos[1] < 60.0 && m.pos[1] > -40.0, "{:?}", m.pos);
    }

    #[test]
    fn height_decides_what_blocks() {
        // a gunship at 84..132 px does not stop a walker 30 px tall; a taller thing it would
        let ship = Collider::new(Solid::Box([40.0, 40.0]), [0.0, 0.0], 0.0, 1.0, [84.0, 132.0], 0);
        let world = World::new(vec![ship]);
        let m = world.move_circle([0.0, 100.0], [0.0, -100.0], 5.0, LOW);
        assert!(close(m.pos[1], 0.0) && m.hit.is_none());
        let m = world.move_circle([0.0, 100.0], [0.0, -100.0], 5.0, [0.0, 90.0]);
        assert!(close(m.pos[1], 45.0));
        assert!(overlap([0.0, 30.0], [29.0, 40.0]) && !overlap([0.0, 30.0], [30.0, 40.0]));
        let swing = Arc { origin: [0.0, 50.0], dir: [0.0, -1.0], reach: 30.0, half_angle: 1.0, z: LOW };
        assert!(world.arc_hits(&swing).is_empty());
        assert_eq!(world.arc_hits(&Arc { z: [80.0, 90.0], ..swing }), vec![0]);
    }

    #[test]
    fn starting_inside_gets_out() {
        let world = World::new(vec![post([0.0, 0.0], 10.0)]);
        let p = world.push_out([3.0, 0.0], 5.0, LOW);
        assert!(close(p[0], 15.0), "{p:?}");
        assert!(world.depth([3.0, 0.0], 5.0, LOW) > 11.9);
        let m = world.move_circle([3.0, 0.0], [0.0, 0.0], 5.0, LOW);
        assert!(close(m.pos[0], 15.0));
    }

    #[test]
    fn characters_are_pushed_apart() {
        let c = |x: f32, y: f32, r: f32| Circle { pos: [x, y], r, z: LOW };
        let mut two = [c(0.0, 0.0, 5.0), c(6.0, 0.0, 5.0), c(100.0, 0.0, 5.0)];
        assert_eq!(separate(&mut two), 1);
        assert!(close(two[0].pos[0], -2.0) && close(two[1].pos[0], 8.0) && close(two[2].pos[0], 100.0));
        assert_eq!(separate(&mut two), 0);
        // on the very same spot they still part
        let mut same = [c(5.0, 5.0, 4.0), c(5.0, 5.0, 4.0)];
        separate(&mut same);
        assert!(close(len(sub(same[0].pos, same[1].pos)), 8.0));
        // one overhead is left alone
        let mut apart = [c(0.0, 0.0, 5.0), Circle { pos: [1.0, 0.0], r: 5.0, z: [84.0, 120.0] }];
        assert_eq!(separate(&mut apart), 0);
        // far apart in the grid, and many
        let mut crowd: Vec<Circle> = (0..50).map(|n| c((n % 7) as f32 * 3.0, (n / 7) as f32 * 3.0, 4.0)).collect();
        for _ in 0..200 {
            if separate(&mut crowd) == 0 {
                break;
            }
        }
        for i in 0..crowd.len() {
            for j in i + 1..crowd.len() {
                assert!(len(sub(crowd[i].pos, crowd[j].pos)) > 7.9);
            }
        }
    }

    #[test]
    fn swing_reaches_what_is_in_front() {
        let arc = Arc { origin: [0.0, 0.0], dir: [1.0, 0.0], reach: 20.0, half_angle: PI / 4.0, z: LOW };
        assert!(arc.hits_circle([15.0, 0.0], 3.0));          // in front
        assert!(arc.hits_circle([22.0, 0.0], 3.0));          // past the tip, within its own radius
        assert!(!arc.hits_circle([24.0, 0.0], 3.0));         // out of reach
        assert!(!arc.hits_circle([-10.0, 0.0], 3.0));        // behind
        assert!(arc.hits_circle([-2.0, 0.0], 3.0));          // behind, but standing on the swinger
        assert!(!arc.hits_circle([0.0, 15.0], 3.0));         // to the side
        assert!(arc.hits_circle([10.0, 10.0], 0.1));         // on the edge
        assert!(arc.hits_circle([8.0, 11.0], 3.0));          // just outside the edge, radius reaches in
        assert!(!arc.hits_circle([8.0, 14.0], 3.0));
        assert!(!arc.hits_circle([16.0, 16.0], 2.0));        // on the edge's line but past its end
        // turned to face down-left, the same answers turn with it
        let d = [-0.7071, 0.7071];
        let arc = Arc { dir: d, origin: [100.0, 100.0], ..arc };
        assert!(arc.hits_circle([100.0 + d[0] * 15.0, 100.0 + d[1] * 15.0], 3.0));
        assert!(!arc.hits_circle([100.0 - d[0] * 15.0, 100.0 - d[1] * 15.0], 3.0));
        assert!(!arc.hits_circle([100.0 + d[0] * 26.0, 100.0 + d[1] * 26.0], 3.0));
    }

    #[test]
    fn swing_reaches_walls() {
        let arc = Arc { origin: [0.0, 0.0], dir: [1.0, 0.0], reach: 20.0, half_angle: PI / 4.0, z: LOW };
        assert!(arc.hits(&wall([18.0, 0.0], [2.0, 50.0], 0.0)));       // a wall across the swing
        assert!(!arc.hits(&wall([23.0, 0.0], [2.0, 50.0], 0.0)));      // too far
        assert!(!arc.hits(&wall([-18.0, 0.0], [2.0, 50.0], 0.0)));     // behind
        assert!(arc.hits(&wall([0.0, 0.0], [5.0, 5.0], 0.3)));         // standing in it
        assert!(arc.hits(&wall([19.5, 0.0], [0.4, 0.4], 0.0)));        // a small box wholly inside, near the tip
        assert!(arc.hits(&wall([21.0, 21.25], [9.0, 8.75], 0.0)));     // only an edge of the swing passes through
        assert!(!arc.hits(&wall([0.0, 12.0], [3.0, 3.0], 0.0)));       // beside the swinger
        assert!(arc.hits(&wall([17.0, 0.0], [2.0, 50.0], 0.5)));       // a turned wall
        assert!(arc.hits(&post([22.0, 0.0], 3.0)) && !arc.hits(&post([0.0, -20.0], 3.0)));
        let world = World::new(vec![wall([18.0, 0.0], [2.0, 50.0], 0.0), post([0.0, -20.0], 3.0), post([10.0, 3.0], 2.0)]);
        let mut hits = world.arc_hits(&arc);
        hits.sort();
        assert_eq!(hits, vec![0, 2]);
    }
}
