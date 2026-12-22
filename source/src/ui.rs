//! A UI drawn in the picture's own pixels: rectangles, bars, circles, lines, text in a built-in 5 x 7 font, and menus
//! that keys, a mouse or a gamepad can work. Nothing is kept between frames: a game fills a `Ui` every frame
//! (`Play::ui`) and the renderer draws its quads over the finished picture.
//!
//! Round and slanted shapes (`Ui::disc`, `ring`, `arc`, `pie`, `line`, `slant`) are cut into rows of whole pixels
//! here, on the CPU, so their edges are as hard as a rectangle's and they lie in the order they were drawn like
//! everything else. A shape costs about one quad for each row of pixels it covers.

use bytemuck::{Pod, Zeroable};

/// One rectangle or one letter.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct UiQuad {
    /// x, y, width, height in picture px, from the top left.
    pub rect: [f32; 4],
    /// The letter's place in the font picture; width 0 for a plain rectangle.
    pub uv: [f32; 4],
    pub colour: [u8; 4],
}

/// Red, green, blue, opacity.
pub type Colour = [u8; 4];
pub const WHITE: Colour = [240, 236, 222, 255];
pub const DIM: Colour = [150, 148, 140, 255];
pub const INK: Colour = [14, 14, 20, 255];
pub const GOLD: Colour = [236, 190, 96, 255];
pub const RED: Colour = [196, 62, 54, 255];
pub const TEAL: Colour = [126, 214, 206, 255];

/// A letter is 5 px wide and 7 tall; letters stand 6 px apart and lines 9.
pub const ADVANCE: f32 = 6.0;
pub const LINE: f32 = 9.0;
/// The font picture: every letter from space to `~` in a row, each in a cell of 6 x 8 px.
pub const FONT_SIZE: (u32, u32) = (95 * 6, 8);

/// The letters from space to `~`, five columns each, the top row in the lowest bit.
const FONT: [[u8; 5]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00], [0x00, 0x00, 0x5F, 0x00, 0x00], [0x00, 0x07, 0x00, 0x07, 0x00], [0x14, 0x7F, 0x14, 0x7F, 0x14],
    [0x24, 0x2A, 0x7F, 0x2A, 0x12], [0x23, 0x13, 0x08, 0x64, 0x62], [0x36, 0x49, 0x55, 0x22, 0x50], [0x00, 0x05, 0x03, 0x00, 0x00],
    [0x00, 0x1C, 0x22, 0x41, 0x00], [0x00, 0x41, 0x22, 0x1C, 0x00], [0x14, 0x08, 0x3E, 0x08, 0x14], [0x08, 0x08, 0x3E, 0x08, 0x08],
    [0x00, 0x50, 0x30, 0x00, 0x00], [0x08, 0x08, 0x08, 0x08, 0x08], [0x00, 0x60, 0x60, 0x00, 0x00], [0x20, 0x10, 0x08, 0x04, 0x02],
    [0x3E, 0x51, 0x49, 0x45, 0x3E], [0x00, 0x42, 0x7F, 0x40, 0x00], [0x42, 0x61, 0x51, 0x49, 0x46], [0x21, 0x41, 0x45, 0x4B, 0x31],
    [0x18, 0x14, 0x12, 0x7F, 0x10], [0x27, 0x45, 0x45, 0x45, 0x39], [0x3C, 0x4A, 0x49, 0x49, 0x30], [0x01, 0x71, 0x09, 0x05, 0x03],
    [0x36, 0x49, 0x49, 0x49, 0x36], [0x06, 0x49, 0x49, 0x29, 0x1E], [0x00, 0x36, 0x36, 0x00, 0x00], [0x00, 0x56, 0x36, 0x00, 0x00],
    [0x08, 0x14, 0x22, 0x41, 0x00], [0x14, 0x14, 0x14, 0x14, 0x14], [0x00, 0x41, 0x22, 0x14, 0x08], [0x02, 0x01, 0x51, 0x09, 0x06],
    [0x32, 0x49, 0x79, 0x41, 0x3E], [0x7E, 0x11, 0x11, 0x11, 0x7E], [0x7F, 0x49, 0x49, 0x49, 0x36], [0x3E, 0x41, 0x41, 0x41, 0x22],
    [0x7F, 0x41, 0x41, 0x22, 0x1C], [0x7F, 0x49, 0x49, 0x49, 0x41], [0x7F, 0x09, 0x09, 0x09, 0x01], [0x3E, 0x41, 0x49, 0x49, 0x7A],
    [0x7F, 0x08, 0x08, 0x08, 0x7F], [0x00, 0x41, 0x7F, 0x41, 0x00], [0x20, 0x40, 0x41, 0x3F, 0x01], [0x7F, 0x08, 0x14, 0x22, 0x41],
    [0x7F, 0x40, 0x40, 0x40, 0x40], [0x7F, 0x02, 0x0C, 0x02, 0x7F], [0x7F, 0x04, 0x08, 0x10, 0x7F], [0x3E, 0x41, 0x41, 0x41, 0x3E],
    [0x7F, 0x09, 0x09, 0x09, 0x06], [0x3E, 0x41, 0x51, 0x21, 0x5E], [0x7F, 0x09, 0x19, 0x29, 0x46], [0x46, 0x49, 0x49, 0x49, 0x31],
    [0x01, 0x01, 0x7F, 0x01, 0x01], [0x3F, 0x40, 0x40, 0x40, 0x3F], [0x1F, 0x20, 0x40, 0x20, 0x1F], [0x3F, 0x40, 0x38, 0x40, 0x3F],
    [0x63, 0x14, 0x08, 0x14, 0x63], [0x07, 0x08, 0x70, 0x08, 0x07], [0x61, 0x51, 0x49, 0x45, 0x43], [0x00, 0x7F, 0x41, 0x41, 0x00],
    [0x02, 0x04, 0x08, 0x10, 0x20], [0x00, 0x41, 0x41, 0x7F, 0x00], [0x04, 0x02, 0x01, 0x02, 0x04], [0x40, 0x40, 0x40, 0x40, 0x40],
    [0x00, 0x01, 0x02, 0x04, 0x00], [0x20, 0x54, 0x54, 0x54, 0x78], [0x7F, 0x48, 0x44, 0x44, 0x38], [0x38, 0x44, 0x44, 0x44, 0x20],
    [0x38, 0x44, 0x44, 0x48, 0x7F], [0x38, 0x54, 0x54, 0x54, 0x18], [0x08, 0x7E, 0x09, 0x01, 0x02], [0x0C, 0x52, 0x52, 0x52, 0x3E],
    [0x7F, 0x08, 0x04, 0x04, 0x78], [0x00, 0x44, 0x7D, 0x40, 0x00], [0x20, 0x40, 0x44, 0x3D, 0x00], [0x7F, 0x10, 0x28, 0x44, 0x00],
    [0x00, 0x41, 0x7F, 0x40, 0x00], [0x7C, 0x04, 0x18, 0x04, 0x78], [0x7C, 0x08, 0x04, 0x04, 0x78], [0x38, 0x44, 0x44, 0x44, 0x38],
    [0x7C, 0x14, 0x14, 0x14, 0x08], [0x08, 0x14, 0x14, 0x18, 0x7C], [0x7C, 0x08, 0x04, 0x04, 0x08], [0x48, 0x54, 0x54, 0x54, 0x20],
    [0x04, 0x3F, 0x44, 0x40, 0x20], [0x3C, 0x40, 0x40, 0x20, 0x7C], [0x1C, 0x20, 0x40, 0x20, 0x1C], [0x3C, 0x40, 0x30, 0x40, 0x3C],
    [0x44, 0x28, 0x10, 0x28, 0x44], [0x0C, 0x50, 0x50, 0x50, 0x3C], [0x44, 0x64, 0x54, 0x4C, 0x44], [0x00, 0x08, 0x36, 0x41, 0x00],
    [0x00, 0x00, 0x7F, 0x00, 0x00], [0x00, 0x41, 0x36, 0x08, 0x00], [0x08, 0x04, 0x08, 0x10, 0x08],
];

/// The font as a picture of one byte a pixel (255 where a letter has ink), `FONT_SIZE` px.
pub fn font_picture() -> Vec<u8> {
    let (w, h) = (FONT_SIZE.0 as usize, FONT_SIZE.1 as usize);
    let mut px = vec![0u8; w * h];
    for (n, glyph) in FONT.iter().enumerate() {
        for (x, column) in glyph.iter().enumerate() {
            for y in 0..7 {
                if column >> y & 1 == 1 {
                    px[y * w + n * 6 + x] = 255;
                }
            }
        }
    }
    px
}

/// What was pressed since the last frame, by keys, mouse or gamepad.
#[derive(Clone, Copy, Default)]
pub struct UiInput {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
    pub accept: bool,
    /// Escape, or a gamepad's Start.
    pub back: bool,
    /// Where the mouse is, in picture px; `None` when it is not over the picture or has not moved.
    pub pointer: Option<[f32; 2]>,
    /// The mouse was moved this frame, so it and not the keys says what is chosen.
    pub moved: bool,
    pub click: bool,
    /// The mouse button is down.
    pub held: bool,
    /// Seconds since the last frame, for whatever moves in the UI.
    pub dt: f32,
}

/// How the world is seen, so that a UI can put something over a thing in it.
#[derive(Clone, Copy, Default)]
pub struct View {
    pub center: [f32; 2],
    pub angle: f32,
    pub squash: f32,
    /// Picture px a world px of height goes up.
    pub rise: f32,
}

/// A frame's UI. `size` is the picture's, in px.
#[derive(Default)]
pub struct Ui {
    pub quads: Vec<UiQuad>,
    pub size: [f32; 2],
    /// How much of their own opacity the things drawn from now on have, 0 to 1. 1 at the start of a frame.
    pub alpha: f32,
    pub view: View,
    /// Screen px to one of this UI's px: 1 (or 0, which means the same) for a UI drawn into the picture. Shapes are
    /// cut and everything is put on this finer grid when it is more.
    pub px: f32,
    /// Where the game's picture is in this UI, x, y, width and height in UI px, and how many UI px one picture px
    /// is. `clear` makes them the whole UI and 1; they differ in a UI at the window's resolution (`clear_screen`).
    pub picture: [f32; 4],
    pub zoom: f32,
}

/// One turn, for `Ui::arc` and `Ui::pie`: angles there are in radians, 0 straight up, growing clockwise.
pub const TURN: f32 = std::f32::consts::TAU;

/// The width of a line of text, in px.
pub fn width(text: &str, scale: f32) -> f32 {
    (text.chars().count() as f32 * ADVANCE - 1.0).max(0.0) * scale
}

/// The width of a `Ui::key`.
pub fn key_width(name: &str) -> f32 {
    width(name, 1.0) + 6.0
}

impl Ui {
    /// Empties it for a new frame of a picture this big.
    pub fn clear(&mut self, size: [f32; 2]) {
        self.quads.clear();
        self.size = size;
        self.alpha = 1.0;
        self.px = 1.0;
        (self.picture, self.zoom) = ([0.0, 0.0, size[0], size[1]], 1.0);
    }

    /// Empties it for a new frame of a UI drawn at the window's resolution (`Play::hud_scale`,
    /// `Renderer::set_hud`). `window` is the window's size in screen px, `px` how many screen px one UI px is, and
    /// `area` where in the window the picture is (x, y, width, height in screen px, as `Renderer::blit_area`), each
    /// of its px `picture_scale` screen px. The UI is then `window / px` large and covers the whole window.
    pub fn clear_screen(&mut self, window: [f32; 2], px: f32, area: [f32; 4], picture_scale: f32) {
        let px = if px > 0.0 { px } else { 1.0 };
        self.clear([window[0] / px, window[1] / px]);
        self.px = px;
        (self.picture, self.zoom) = (area.map(|v| v / px), picture_scale / px);
    }

    /// Screen px to a UI px.
    fn grain(&self) -> f32 {
        if self.px > 0.0 { self.px } else { 1.0 }
    }

    /// The nearest place on the grid of screen px.
    fn snap(&self, v: f32) -> f32 {
        let k = self.grain();
        if k == 1.0 { v.round() } else { (v * k).round() / k }
    }

    /// Where in the UI a place in the world is, `z` px above the ground.
    pub fn over(&self, at: [f32; 2], z: f32) -> [f32; 2] {
        let v = &self.view;
        let (s, c) = v.angle.sin_cos();
        let d = [at[0] - v.center[0], at[1] - v.center[1]];
        let on = [d[0] * c - d[1] * s, (d[0] * s + d[1] * c) * v.squash - z * v.rise];
        // a UI that was never cleared has the picture all over it
        let (p, zoom) = if self.zoom > 0.0 { (self.picture, self.zoom) } else { ([0.0, 0.0, self.size[0], self.size[1]], 1.0) };
        [self.snap(on[0] * zoom + (p[0] + p[2] * 0.5)), self.snap(on[1] * zoom + (p[1] + p[3] * 0.5))]
    }

    fn seen(&self, c: Colour) -> Colour {
        [c[0], c[1], c[2], (c[3] as f32 * self.alpha.clamp(0.0, 1.0)).round() as u8]
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, colour: Colour) {
        if w > 0.0 && h > 0.0 {
            self.quads.push(UiQuad { rect: [self.snap(x), self.snap(y), self.snap(w), self.snap(h)], uv: [0.0; 4], colour: self.seen(colour) });
        }
    }

    /// Draws a shape a row of screen px at a time. For every row from y0 to y1 that is inside the UI, `runs` is given
    /// the height of the row's middle (in UI px), the first column of screen px after the UI's right edge, and a
    /// list to put the row's runs of px in: first column, and the column after the last. A run is one quad, and a
    /// run that is the same as one in the row above makes that one's quad taller instead of adding its own.
    fn rows(&mut self, y0: f32, y1: f32, colour: Colour, mut runs: impl FnMut(f32, i32, &mut Vec<(i32, i32)>)) {
        let (k, colour) = (self.grain(), self.seen(colour));
        if colour[3] == 0 {
            return;
        }
        // a UI that was never given a size has no edge
        let edge = |n: usize| if self.size[n] > 0.0 { (self.size[n] * k).ceil() as i32 } else { 1_000_000 };
        let (right, r0, r1) = (edge(0), (y0 * k).floor().clamp(0.0, 1e6) as i32, ((y1 * k).ceil().min(1e6) as i32).min(edge(1)));
        // the runs of the row above with their quads, and this row's
        let (mut above, mut here): (Vec<(i32, i32, usize)>, Vec<(i32, i32, usize)>) = (Vec::new(), Vec::new());
        let mut row_runs = Vec::new();
        for row in r0..r1 {
            row_runs.clear();
            runs((row as f32 + 0.5) / k, right, &mut row_runs);
            for &(from, to) in &row_runs {
                let (from, to) = (from.max(0), to.min(right));
                if from >= to {
                    continue;
                }
                if let Some(&(_, _, quad)) = above.iter().find(|a| (a.0, a.1) == (from, to)) {
                    self.quads[quad].rect[3] = (row + 1) as f32 / k - self.quads[quad].rect[1];
                    here.push((from, to, quad));
                } else {
                    here.push((from, to, self.quads.len()));
                    self.quads.push(UiQuad { rect: [from as f32 / k, row as f32 / k, (to - from) as f32 / k, 1.0 / k], uv: [0.0; 4], colour });
                }
            }
            std::mem::swap(&mut above, &mut here);
            here.clear();
        }
    }

    /// Fills every screen px whose middle `inside` says belongs to a shape, looking only at the box from x0, y0 to
    /// x1, y1 and never past the UI's edge. Every px in the box is asked about: shapes that know their own rows
    /// use `rows`.
    fn fill(&mut self, [x0, y0, x1, y1]: [f32; 4], colour: Colour, inside: impl Fn(f32, f32) -> bool) {
        let k = self.grain();
        let (c0, c1) = ((x0 * k).floor().clamp(0.0, 1e6) as i32, (x1 * k).ceil().min(1e6) as i32);
        self.rows(y0, y1, colour, |y, right, runs| {
            let (mut start, c1) = (None, c1.min(right));
            for col in c0..=c1 {
                let on = col < c1 && inside((col as f32 + 0.5) / k, y);
                match (on, start) {
                    (true, None) => start = Some(col),
                    (false, Some(from)) => {
                        start = None;
                        runs.push((from, col));
                    }
                    _ => {}
                }
            }
        });
    }

    /// The middle of a round shape, moved to the nearest corner or middle of a screen px: the shape is then the same
    /// on both sides. On a corner (whole numbers, in a UI drawn into the picture) a radius of r is 2 r px across; on
    /// the middle of a px (numbers ending in .5) it is 2 r - 1 px across for a radius ending in .5 too.
    fn hub(&self, cx: f32, cy: f32) -> (f32, f32) {
        let k = self.grain() * 2.0;
        ((cx * k).round() / k, (cy * k).round() / k)
    }

    /// A filled circle round cx, cy.
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, colour: Colour) {
        self.arc(cx, cy, r, r, 0.0, TURN, colour);
    }

    /// A circle's outline, `thick` px wide, inside the radius.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, thick: f32, colour: Colour) {
        self.arc(cx, cy, r, thick, 0.0, TURN, colour);
    }

    /// A slice of a filled circle, from the angle `from` clockwise to `to` (radians, 0 straight up; `TURN` is all
    /// the way round): the part of a cooldown that is left, say.
    pub fn pie(&mut self, cx: f32, cy: f32, r: f32, from: f32, to: f32, colour: Colour) {
        self.arc(cx, cy, r, r, from, to, colour);
    }

    /// Part of a ring: `thick` px wide inside the radius, from the angle `from` clockwise to `to` (radians, 0
    /// straight up). Nothing is drawn if `to` is not more than `from`; a whole turn or more is the whole ring.
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, thick: f32, from: f32, to: f32, colour: Colour) {
        let sweep = to - from;
        // (a middle or a radius that is no number draws nothing)
        if r <= 0.0 || thick <= 0.0 || sweep <= 0.0 || sweep.is_nan() || !(cx + cy + r).is_finite() {
            return;
        }
        let k = self.grain();
        let (cx, cy) = self.hub(cx, cy);
        let (outer, inner) = (r * r, if thick < r { (r - thick) * (r - thick) } else { -1.0 });
        // the directions the part begins and ends at, on a screen whose y goes down
        // (of angles within one turn, so that a part ending at a whole turn ends just where one beginning at 0 begins)
        let (from, to) = (from.rem_euclid(TURN), to.rem_euclid(TURN));
        let ((ax, ay), (bx, by)) = ((from.sin(), -from.cos()), (to.sin(), -to.cos()));
        let whole = sweep >= TURN;
        self.rows(cy - r, cy + r, colour, |y, right, runs| {
            let dy = y - cy;
            // a px is in the circle of radius² `rr` when its middle is: the columns that are, on this row
            let chord = |rr: f32| {
                let off = |col: i32| {
                    let dx = (col as f32 + 0.5) / k - cx;
                    dx * dx + dy * dy
                };
                if rr < dy * dy {
                    return (0, 0);
                }
                let half = (rr - dy * dy).sqrt();
                let (mut a, mut b) = ((((cx - half) * k - 0.5).ceil() as i32).clamp(0, right), (((cx + half) * k - 0.5).floor() as i32).saturating_add(1).clamp(0, right));
                // the root is rounded: the test every px would be given has the last word
                while a < b && off(a) > rr { a += 1; }
                while a > 0 && off(a - 1) <= rr { a -= 1; }
                while b > a && off(b - 1) > rr { b -= 1; }
                while b < right && off(b) <= rr { b += 1; }
                (a, b)
            };
            let ((a, b), (ha, hb)) = (chord(outer), if inner >= 0.0 { chord(inner) } else { (0, 0) });
            let parts = if ha < hb { [(a, ha), (hb, b)] } else { [(a, b), (0, 0)] };
            for (a, b) in parts {
                if whole {
                    runs.push((a, b));
                    continue;
                }
                // only part of the way round: every px of the ring is asked on which side of the two ends it is
                let mut start = None;
                for col in a.max(0)..=b {
                    let dx = (col as f32 + 0.5) / k - cx;
                    let (after, before) = (ax * dy - ay * dx, dx * by - dy * bx);
                    // a px just on the end belongs to the part that begins there, so parts side by side share no px;
                    // the px in the very middle is in every part
                    let on = col < b && (if sweep <= TURN * 0.5 { after >= 0.0 && before > 0.0 } else { after >= 0.0 || before > 0.0 } || (dx == 0.0 && dy == 0.0));
                    match (on, start) {
                        (true, None) => start = Some(col),
                        (false, Some(s)) => {
                            start = None;
                            runs.push((s, col));
                        }
                        _ => {}
                    }
                }
            }
        });
    }

    /// A straight line from `a` to `b`, `thick` px wide, with round ends. One no wider than a screen px is drawn
    /// the pixel-art way: one px in every column (or row, if it is steeper than it is long), from the px `a` is in
    /// to the px `b` is in.
    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], thick: f32, colour: Colour) {
        let k = self.grain();
        if thick <= 0.0 {
            return;
        }
        if thick * k < 1.5 {
            let colour = self.seen(colour);
            // always from the same end, so a line is the same px whichever way round it is given
            let (a, b) = if (a[0], a[1]) <= (b[0], b[1]) { (a, b) } else { (b, a) };
            // whole screen px, in numbers wide enough that a line to somewhere far outside the UI is still counted right
            let [ax, ay, bx, by] = [a[0], a[1], b[0], b[1]].map(|v| (v * k).floor().clamp(-1e9, 1e9) as i64);
            let (dx, dy) = (bx - ax, by - ay);
            let (n, flat) = (dx.abs().max(dy.abs()), dx.abs() >= dy.abs());
            let at = |i: i64| if n == 0 { (ax, ay) } else { (ax + (dx * i * 2 + n * dx.signum()) / (2 * n), ay + (dy * i * 2 + n * dy.signum()) / (2 * n)) };
            // a UI that was never given a size has no edge
            let edge = |n: usize| if self.size[n] > 0.0 { (self.size[n] * k).ceil() as i64 } else { 1_000_000 };
            // only the steps that are inside the UI along the line's long side are walked: there it moves one px a step
            let (from, step, end) = if flat { (ax, dx.signum(), edge(0)) } else { (ay, dy.signum(), edge(1)) };
            let (mut i, last_step) = match step {
                1 => ((-from).max(0), n.min(end - 1 - from)),
                -1 => ((from - (end - 1)).max(0), n.min(from)),
                _ => (0, if (0..end).contains(&from) { 0 } else { -1 }),
            };
            // px in a row (or a column) one after the other are one quad
            while i <= last_step {
                let (first, mut last) = (at(i), at(i));
                while i < last_step && (if flat { at(i + 1).1 == first.1 } else { at(i + 1).0 == first.0 }) {
                    i += 1;
                    last = at(i);
                }
                i += 1;
                let (x, y) = (first.0.min(last.0), first.1.min(last.1));
                let (w, h) = ((first.0 - last.0).abs() + 1, (first.1 - last.1).abs() + 1);
                // and nothing beside the UI on its short side
                if x < 0 || y < 0 || x + w > edge(0) || y + h > edge(1) {
                    continue;
                }
                self.quads.push(UiQuad { rect: [x as f32 / k, y as f32 / k, w as f32 / k, h as f32 / k], uv: [0.0; 4], colour });
            }
            return;
        }
        let (d, half) = ([b[0] - a[0], b[1] - a[1]], thick * 0.5);
        let len2 = (d[0] * d[0] + d[1] * d[1]).max(1e-9);
        self.fill([a[0].min(b[0]) - half, a[1].min(b[1]) - half, a[0].max(b[0]) + half, a[1].max(b[1]) + half], colour, |x, y| {
            // how far the px is from the nearest place on the line
            let t = (((x - a[0]) * d[0] + (y - a[1]) * d[1]) / len2).clamp(0.0, 1.0);
            let (ox, oy) = (x - a[0] - d[0] * t, y - a[1] - d[1] * t);
            ox * ox + oy * oy <= half * half
        });
    }

    /// The slanted box all slanted shapes are cut from: the rectangle x, y, w, h with its top edge pushed `lean` px
    /// to the right of its bottom edge (to the left if negative), less `cut` px off its left, top, right and bottom.
    fn sheared(&mut self, [x, y, w, h]: [f32; 4], lean: f32, cut: [f32; 4], colour: Colour) {
        let k = self.grain();
        let [x, y, w, h] = [x, y, w, h].map(|v| self.snap(v));
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.rows(y + cut[1], y + h - cut[3], colour, |py, _, runs| {
            // every row of px is pushed a whole number of px, so the steps of the two sides are the same
            // (toward the bottom edge's place, so that a lean to the left is the mirror of one to the right)
            let push = (lean * (y + h - py) / h * k).trunc() as i32;
            runs.push(((((x + cut[0]) * k).round() as i32).saturating_add(push), (((x + w - cut[2]) * k).round() as i32).saturating_add(push)));
        });
    }

    /// A slanted rectangle: x, y, w, h with its top edge pushed `lean` px to the right of its bottom edge (to the
    /// left if `lean` is negative, as the mirror picture). The bottom left corner stays at x, y + h.
    pub fn slant(&mut self, x: f32, y: f32, w: f32, h: f32, lean: f32, colour: Colour) {
        self.sheared([x, y, w, h], lean, [0.0; 4], colour);
    }

    /// `Ui::bar`, slanted like `Ui::slant`: a bar that is `part` (0..1) full.
    pub fn slant_bar(&mut self, x: f32, y: f32, w: f32, h: f32, lean: f32, part: f32, fill: Colour, back: Colour) {
        self.sheared([x, y, w, h], lean, [0.0; 4], INK);
        self.sheared([x, y, w, h], lean, [1.0; 4], back);
        let full = self.snap((self.snap(w) - 2.0) * part.clamp(0.0, 1.0));
        if full > 0.0 {
            self.sheared([x, y, w, h], lean, [1.0, 1.0, self.snap(w) - 1.0 - full, 1.0], fill);
        }
    }

    /// The outline of a rectangle, 1 px thick, inside it.
    pub fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, colour: Colour) {
        self.rect(x, y, w, 1.0, colour);
        self.rect(x, y + h - 1.0, w, 1.0, colour);
        self.rect(x, y + 1.0, 1.0, h - 2.0, colour);
        self.rect(x + w - 1.0, y + 1.0, 1.0, h - 2.0, colour);
    }

    /// Darkens the whole picture: 0 not at all, 1 to black.
    pub fn dim(&mut self, by: f32) {
        self.rect(0.0, 0.0, self.size[0], self.size[1], [8, 8, 14, (by.clamp(0.0, 1.0) * 255.0) as u8]);
    }

    /// A dark box with a thin edge, to put text on.
    pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.rect(x, y, w, h, [12, 12, 18, 215]);
        self.frame(x, y, w, h, [96, 92, 84, 255]);
    }

    /// A bar that is `part` (0..1) full.
    pub fn bar(&mut self, x: f32, y: f32, w: f32, h: f32, part: f32, fill: Colour, back: Colour) {
        self.rect(x, y, w, h, INK);
        self.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, back);
        self.rect(x + 1.0, y + 1.0, ((w - 2.0) * part.clamp(0.0, 1.0)).ceil(), h - 2.0, fill);
    }

    /// Text with its top left at x, y; `scale` whole picture px to a font px. A character the font does not have
    /// is drawn as `?`. Returns the width.
    pub fn text(&mut self, x: f32, y: f32, scale: f32, colour: Colour, text: &str) -> f32 {
        let (x, y, colour) = (self.snap(x), self.snap(y), self.seen(colour));
        for (n, c) in text.chars().enumerate() {
            let code = if (' '..='~').contains(&c) { c as u32 - 32 } else { '?' as u32 - 32 };
            if code != 0 {
                self.quads.push(UiQuad { rect: [x + n as f32 * ADVANCE * scale, y, 5.0 * scale, 7.0 * scale], uv: [code as f32 * 6.0, 0.0, 5.0, 7.0], colour });
            }
        }
        width(text, scale)
    }

    /// Text with a dark copy one font px down and right of it, so it reads on any ground.
    pub fn label(&mut self, x: f32, y: f32, scale: f32, colour: Colour, text: &str) -> f32 {
        self.text(x + scale, y + scale, scale, [INK[0], INK[1], INK[2], colour[3]], text);
        self.text(x, y, scale, colour, text)
    }

    /// A rectangle that goes from one opacity to another, along its width or down its height.
    pub fn fade(&mut self, [x, y, w, h]: [f32; 4], colour: Colour, from: f32, to: f32, down: bool) {
        let long = if down { h } else { w };
        let n = (long / 2.0).ceil().clamp(1.0, 24.0);
        for i in 0..n as usize {
            let (a, b) = ((i as f32 * long / n).round(), ((i + 1) as f32 * long / n).round());
            let c = [colour[0], colour[1], colour[2], (colour[3] as f32 * (from + (to - from) * (i as f32 + 0.5) / n)) as u8];
            if down { self.rect(x, y + a, w, b - a, c) } else { self.rect(x + a, y, b - a, h, c) }
        }
    }

    /// A picture in one colour, drawn in text: a px for every `#`.
    pub fn icon(&mut self, x: f32, y: f32, colour: Colour, rows: &[&str]) {
        for (n, row) in rows.iter().enumerate() {
            let mut at = 0;
            for run in row.as_bytes().chunk_by(|a, b| a == b) {
                if run[0] == b'#' {
                    self.rect(x + at as f32, y + n as f32, run.len() as f32, 1.0, colour);
                }
                at += run.len();
            }
        }
    }

    /// A key of the keyboard with its name on it, 11 px tall. Returns the width.
    pub fn key(&mut self, x: f32, y: f32, name: &str) -> f32 {
        let w = key_width(name);
        self.rect(x + 1.0, y, w - 2.0, 11.0, [40, 38, 44, 255]);
        self.rect(x, y + 1.0, w, 9.0, [40, 38, 44, 255]);
        self.rect(x + 1.0, y + 1.0, w - 2.0, 8.0, [226, 220, 204, 255]);
        self.rect(x + 1.0, y + 9.0, w - 2.0, 1.0, [150, 142, 128, 255]);
        self.text(x + 3.0, y + 2.0, 1.0, [36, 34, 42, 255], name);
        w
    }

    /// A label in the middle of the picture's width.
    pub fn centred(&mut self, y: f32, scale: f32, colour: Colour, text: &str) {
        self.label(((self.size[0] - width(text, scale)) * 0.5).floor(), y, scale, colour, text);
    }
}

/// One line of a menu.
pub enum Item {
    Button(String),
    /// A name and how far along it is, 0 to 1.
    Slider(String, f32),
    Switch(String, bool),
}

/// What a frame's input did in a menu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Did {
    /// Another line is chosen.
    Moved,
    /// The button on this line was taken.
    Took(usize),
    /// The slider or the switch on this line has a new value.
    Set(usize),
}

/// A list in the middle of the picture under a heading. Up and down (or the mouse) move the choice; accept (or a
/// click) takes a button or flips a switch; left and right (or dragging) move a slider.
pub struct Menu {
    pub heading: String,
    pub items: Vec<Item>,
    pub chosen: usize,
    /// Seconds it has been there: it comes up out of nothing.
    age: f32,
    /// Where the light behind the chosen line is, in lines: it glides after the choice.
    glow: f32,
    /// The slider the mouse has hold of.
    grabbed: Option<usize>,
}

const ROW: f32 = 15.0;
/// A slider is 20 marks of 3 px, each 1 px from the next.
const MARKS: f32 = 20.0;
const TRACK: f32 = MARKS * 4.0;

impl Menu {
    pub fn new(heading: &str, items: Vec<Item>) -> Menu {
        Menu { heading: heading.to_string(), items, chosen: 0, age: 0.0, glow: 0.0, grabbed: None }
    }

    /// Lines of buttons only.
    pub fn list(heading: &str, items: &[&str]) -> Menu {
        Menu::new(heading, items.iter().map(|s| Item::Button(s.to_string())).collect())
    }

    /// Chooses a line without the light gliding there.
    pub fn choose(&mut self, n: usize) {
        self.chosen = n;
        self.glow = n as f32;
    }

    /// The name on a line.
    pub fn name(&self, n: usize) -> &str {
        match &self.items[n] {
            Item::Button(s) | Item::Slider(s, _) | Item::Switch(s, _) => s,
        }
    }

    /// The heading's scale: as large as the picture has room for.
    fn scale(&self, size: [f32; 2]) -> f32 {
        if width(&self.heading, 3.0) < size[0] - 24.0 && size[1] >= 200.0 { 3.0 } else { 2.0 }
    }

    /// Px from the top of the heading to the first line.
    fn head(&self, size: [f32; 2]) -> f32 {
        self.scale(size) * 7.0 + 22.0
    }

    /// Where each line is: x, y, width, height.
    fn rows(&self, size: [f32; 2]) -> Vec<[f32; 4]> {
        let wide = self.items.iter().any(|i| !matches!(i, Item::Button(_)));
        let w = if wide { 226.0f32.min(size[0] - 8.0) } else { (0..self.items.len()).map(|n| width(self.name(n), 1.0)).fold(70.0, f32::max) + 50.0 };
        let tall = self.head(size) + self.items.len() as f32 * ROW;
        let top = ((size[1] - tall) * 0.5 - 4.0).max(4.0).floor() + self.head(size);
        (0..self.items.len()).map(|n| [((size[0] - w) * 0.5).floor(), top + n as f32 * ROW, w, ROW]).collect()
    }

    /// Where the slider of a line begins.
    fn track(row: &[f32; 4]) -> f32 {
        row[0] + row[2] - TRACK - 36.0
    }

    /// Takes a frame's input.
    pub fn step(&mut self, input: &UiInput, size: [f32; 2]) -> Option<Did> {
        self.age += input.dt;
        self.glow += (self.chosen as f32 - self.glow) * (1.0 - (-input.dt * 22.0).exp());
        let n = self.items.len();
        if n == 0 {
            return None;
        }
        let (rows, was) = (self.rows(size), self.chosen);
        if input.up {
            self.chosen = (self.chosen + n - 1) % n;
        }
        if input.down {
            self.chosen = (self.chosen + 1) % n;
        }
        if !input.held && !input.click {
            self.grabbed = None;
        }
        let under = input.pointer.and_then(|p| rows.iter().position(|r| p[0] >= r[0] && p[0] < r[0] + r[2] && p[1] >= r[1] && p[1] < r[1] + r[3]));
        if let (Some(i), true, None) = (under, input.moved || input.click, self.grabbed) {
            self.chosen = i;
        }
        let clicked = input.click && under.is_some();
        let i = self.chosen;
        let aside = input.right as i32 as f32 - input.left as i32 as f32;
        match &mut self.items[i] {
            Item::Button(_) if input.accept || clicked => return Some(Did::Took(i)),
            Item::Switch(_, on) if input.accept || clicked || aside != 0.0 => {
                *on = !*on;
                return Some(Did::Set(i));
            }
            Item::Slider(_, v) => {
                let from = Menu::track(&rows[i]);
                if clicked && input.pointer.is_some_and(|p| p[0] >= from - 6.0) {
                    self.grabbed = Some(i);
                }
                let mut new = *v + aside * 0.05;
                if let (Some(_), Some(p)) = (self.grabbed, input.pointer) {
                    new = (p[0] - from) / TRACK;
                }
                let new = ((new * MARKS).round() / MARKS).clamp(0.0, 1.0);
                if new != *v {
                    *v = new;
                    return Some(Did::Set(i));
                }
            }
            _ => {}
        }
        (self.chosen != was).then_some(Did::Moved)
    }

    pub fn draw(&self, ui: &mut Ui) {
        let rows = self.rows(ui.size);
        let Some(first) = rows.first() else { return };
        let before = ui.alpha;
        ui.alpha *= (self.age / 0.16).min(1.0);
        // it settles into place from a little below
        let drop = ((1.0 - self.age / 0.16).max(0.0).powi(2) * 6.0).round();
        heading(ui, first[1] - self.head(ui.size) + drop, self.scale(ui.size), &self.heading);

        // the light behind the chosen line, brightest in the middle
        let (y, half) = (first[1] + (self.glow * ROW).round() + drop, (first[2] * 0.5).floor());
        for (from, to, x) in [(0.0, 1.0, first[0]), (1.0, 0.0, first[0] + half)] {
            ui.fade([x, y, half, ROW - 1.0], [236, 190, 96, 70], from, to, false);
            ui.fade([x, y, half, 1.0], [236, 190, 96, 170], from, to, false);
            ui.fade([x, y + ROW - 2.0, half, 1.0], [236, 190, 96, 170], from, to, false);
        }
        for (n, (r, item)) in rows.iter().zip(&self.items).enumerate() {
            let colour = if n == self.chosen { [255, 226, 150, 255] } else { [206, 202, 190, 255] };
            let (left, y) = (r[0] + 10.0, r[1] + 3.0 + drop);
            match item {
                Item::Button(name) => ui.centred(y, 1.0, colour, name),
                Item::Slider(name, v) => {
                    ui.label(left, y, 1.0, colour, name);
                    let from = Menu::track(r);
                    ui.rect(from - 2.0, y - 1.0, TRACK + 3.0, 9.0, [12, 12, 18, 200]);
                    for m in 0..MARKS as usize {
                        let on = (m as f32) < (v * MARKS).round();
                        ui.rect(from + m as f32 * 4.0, y + 1.0, 3.0, 5.0, if !on { [58, 56, 62, 255] } else if n == self.chosen { GOLD } else { [176, 150, 98, 255] });
                    }
                    let part = format!("{:.0}", v * 100.0);
                    ui.label(r[0] + r[2] - 10.0 - width(&part, 1.0), y, 1.0, colour, &part);
                }
                Item::Switch(name, on) => {
                    ui.label(left, y, 1.0, colour, name);
                    let x = r[0] + r[2] - 32.0;
                    ui.rect(x, y - 1.0, 22.0, 9.0, if *on { [112, 88, 44, 255] } else { [40, 38, 44, 255] });
                    ui.rect(if *on { x + 12.0 } else { x + 1.0 }, y, 9.0, 7.0, if *on { GOLD } else { [120, 116, 110, 255] });
                    let word = if *on { "On" } else { "Off" };
                    ui.label(x - 6.0 - width(word, 1.0), y, 1.0, colour, word);
                }
            }
        }
        ui.alpha = before;
    }
}

/// A heading in the middle of the picture's width, over a thin line with a diamond in it.
pub fn heading(ui: &mut Ui, y: f32, scale: f32, text: &str) {
    ui.centred(y, scale, WHITE, text);
    let (mid, line) = ((ui.size[0] * 0.5).floor(), y + scale * 7.0 + 7.0);
    ui.fade([mid - 80.0, line, 74.0, 1.0], GOLD, 0.0, 1.0, false);
    ui.fade([mid + 7.0, line, 74.0, 1.0], GOLD, 1.0, 0.0, false);
    ui.icon(mid - 2.0, line - 2.0, GOLD, &["..#..", ".###.", "#####", ".###.", "..#.."]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [400.0, 300.0];

    fn menu() -> Menu {
        Menu::new("OPTIONS", vec![Item::Slider("Music".into(), 0.5), Item::Switch("Shake".into(), true), Item::Button("Back".into())])
    }

    /// How many quads cover each screen px of a UI of w x h UI px: what the GPU would draw.
    fn painted(ui: &Ui, w: usize, h: usize) -> Vec<u8> {
        let k = ui.grain();
        let (w, h) = ((w as f32 * k) as usize, (h as f32 * k) as usize);
        let mut px = vec![0u8; w * h];
        for q in &ui.quads {
            let [x0, y0, x1, y1] = [q.rect[0], q.rect[1], q.rect[0] + q.rect[2], q.rect[1] + q.rect[3]].map(|v| (v * k).round() as usize);
            // every quad lies on the grid of screen px
            assert!(((q.rect[0] * k).round() - q.rect[0] * k).abs() < 1e-3 && ((q.rect[2] * k).round() - q.rect[2] * k).abs() < 1e-3, "{:?}", q.rect);
            for y in y0..y1.min(h) {
                for x in x0..x1.min(w) {
                    px[y * w + x] += 1;
                }
            }
        }
        px
    }

    fn ui(px: f32) -> Ui {
        let mut ui = Ui::default();
        ui.clear([100.0, 100.0]);
        ui.px = px;
        ui
    }

    fn count(px: &[u8]) -> usize {
        px.iter().filter(|&&p| p > 0).count()
    }

    #[test]
    fn a_disc_is_round_the_same_on_all_sides_and_no_px_is_drawn_twice() {
        for (grain, r) in [(1.0, 20.0f32), (1.0, 5.0), (3.0, 20.0), (2.0, 7.5)] {
            let mut u = ui(grain);
            u.disc(50.0, 50.0, r, WHITE);
            let n = (100.0 * grain) as usize;
            let px = painted(&u, 100, 100);
            assert!(px.iter().all(|&p| p <= 1), "a px of a see-through disc would be drawn twice");
            let area = std::f32::consts::PI * r * r * grain * grain;
            assert!((count(&px) as f32 - area).abs() < area * 0.03 + 4.0, "{} px for an area of {area}", count(&px));
            for y in 0..n {
                for x in 0..n {
                    assert_eq!(px[y * n + x], px[y * n + n - 1 - x]);
                    assert_eq!(px[y * n + x], px[(n - 1 - y) * n + x]);
                    assert_eq!(px[y * n + x], px[x * n + y]);
                }
            }
            // as wide as it should be, and about a quad a row
            let across = (0..n).filter(|&x| px[n / 2 * n + x] > 0).count();
            assert_eq!(across as f32, 2.0 * r * grain);
            assert!(u.quads.len() <= across, "{} quads for {across} rows", u.quads.len());
        }
    }

    #[test]
    fn a_ring_has_a_hole_and_an_arc_is_its_share_of_the_ring() {
        let mut u = ui(1.0);
        u.ring(50.0, 50.0, 30.0, 4.0, WHITE);
        let ring = painted(&u, 100, 100);
        assert_eq!(ring[50 * 100 + 50], 0);
        assert_eq!((ring[50 * 100 + 20], ring[50 * 100 + 23], ring[50 * 100 + 24]), (1, 1, 0));
        assert_eq!((ring[50 * 100 + 79], ring[50 * 100 + 76], ring[50 * 100 + 75]), (1, 1, 0));
        // a quarter from straight up to the right is the top right quarter, and four quarters are the ring
        let mut u = ui(1.0);
        u.arc(50.0, 50.0, 30.0, 4.0, 0.0, TURN / 4.0, WHITE);
        let quarter = painted(&u, 100, 100);
        assert_eq!(count(&quarter) * 4, count(&ring));
        for y in 0..100 {
            for x in 0..100 {
                assert_eq!(quarter[y * 100 + x], if x >= 50 && y < 50 { ring[y * 100 + x] } else { 0 });
            }
        }
        // angles go clockwise, past a whole turn too; nothing for an arc of no length
        let mut u = ui(1.0);
        u.arc(50.0, 50.0, 30.0, 4.0, TURN * 0.75, TURN * 1.25, WHITE);
        let top = painted(&u, 100, 100);
        assert_eq!(count(&top) * 2, count(&ring));
        assert!((0..100).all(|x| (50..100).all(|y| top[y * 100 + x] == 0)));
        let mut u = ui(1.0);
        u.arc(50.0, 50.0, 30.0, 4.0, 1.0, 1.0, WHITE);
        u.pie(50.0, 50.0, 30.0, 2.0, 1.0, WHITE);
        assert!(u.quads.is_empty());
    }

    #[test]
    fn a_pie_is_its_share_of_the_disc() {
        let (mut whole, mut half, mut third) = (ui(2.0), ui(2.0), ui(2.0));
        whole.disc(50.0, 50.0, 24.0, WHITE);
        half.pie(50.0, 50.0, 24.0, TURN / 4.0, TURN * 0.75, WHITE);
        third.pie(50.0, 50.0, 24.0, 0.3, 0.3 + TURN / 3.0, WHITE);
        let all = count(&painted(&whole, 100, 100));
        assert_eq!(count(&painted(&half, 100, 100)) * 2, all);
        assert!((count(&painted(&third, 100, 100)) as f32 * 3.0 - all as f32).abs() < all as f32 * 0.02);
    }

    #[test]
    fn a_thin_line_is_one_px_a_step_from_end_to_end() {
        for (a, b) in [([10.0, 10.0], [60.0, 25.0]), ([60.0, 25.0], [10.0, 10.0]), ([30.0, 80.0], [20.0, 5.0]), ([5.0, 5.0], [40.0, 40.0]), ([7.0, 9.0], [7.0, 9.0]), ([90.0, 3.0], [12.0, 3.0])] {
            let mut u = ui(1.0);
            u.line(a, b, 1.0, WHITE);
            let px = painted(&u, 100, 100);
            let long = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()) as usize + 1;
            assert_eq!(count(&px), long, "{a:?} to {b:?}");
            assert!(px.iter().all(|&p| p <= 1));
            assert_eq!((px[a[1] as usize * 100 + a[0] as usize], px[b[1] as usize * 100 + b[0] as usize]), (1, 1));
        }
        // the same line drawn from either end is the same px
        let (mut there, mut back) = (ui(1.0), ui(1.0));
        there.line([10.0, 10.0], [60.0, 25.0], 1.0, WHITE);
        back.line([60.0, 25.0], [10.0, 10.0], 1.0, WHITE);
        assert!(painted(&there, 100, 100) == painted(&back, 100, 100));
        // level, it is one quad
        let mut u = ui(1.0);
        u.line([12.0, 3.0], [90.0, 3.0], 1.0, WHITE);
        assert_eq!(u.quads.len(), 1);
    }

    #[test]
    fn a_thick_line_is_as_wide_as_asked() {
        let mut u = ui(1.0);
        u.line([20.0, 50.0], [80.0, 50.0], 6.0, WHITE);
        let px = painted(&u, 100, 100);
        assert_eq!((0..100).filter(|&y| px[y * 100 + 50] > 0).count(), 6);
        // round ends reach half the width past the ends, and no further
        assert_eq!((px[50 * 100 + 17], px[50 * 100 + 16], px[50 * 100 + 82], px[50 * 100 + 83]), (1, 0, 1, 0));
        let mut u = ui(1.0);
        u.line([20.3, 20.1], [80.0, 43.7], 4.0, WHITE);
        let px = painted(&u, 100, 100);
        let area = 4.0 * (59.7f32 * 59.7 + 23.6 * 23.6).sqrt() + std::f32::consts::PI * 4.0;
        assert!((count(&px) as f32 - area).abs() < area * 0.05, "{} px for an area of {area}", count(&px));
        assert!(px.iter().all(|&p| p <= 1));
    }

    #[test]
    fn a_slanted_rectangle_keeps_its_width_and_steps_evenly() {
        let mut u = ui(1.0);
        u.slant(20.0, 30.0, 40.0, 8.0, 8.0, WHITE);
        let px = painted(&u, 100, 100);
        for row in 0..8 {
            let on: Vec<usize> = (0..100).filter(|&x| px[(30 + row) * 100 + x] > 0).collect();
            // the bottom row starts at x; each row above it one px further right
            assert_eq!((on.len(), on[0]), (40, 20 + 7 - row), "row {row}");
        }
        assert_eq!(count(&px), 320);
        // leaning the other way it mirrors; with no lean it is one quad, a rectangle
        let mut left = ui(1.0);
        left.slant(20.0, 30.0, 40.0, 8.0, -8.0, WHITE);
        let on: Vec<usize> = (0..100).filter(|&x| painted(&left, 100, 100)[30 * 100 + x] > 0).collect();
        assert_eq!((on.len(), on[0]), (40, 13));
        // the mirror picture of the lean to the right: its bottom row has not moved either
        let on: Vec<usize> = (0..100).filter(|&x| painted(&left, 100, 100)[37 * 100 + x] > 0).collect();
        assert_eq!((on.len(), on[0]), (40, 20));
        let mut flat = ui(1.0);
        flat.slant(20.0, 30.0, 40.0, 8.0, 0.0, WHITE);
        assert_eq!(flat.quads.len(), 1);
        assert_eq!(flat.quads[0].rect, [20.0, 30.0, 40.0, 8.0]);
    }

    #[test]
    fn a_slanted_bar_fills_by_its_part_inside_an_edge_of_one_px() {
        let fill = |part: f32| {
            let mut u = ui(1.0);
            u.slant_bar(20.0, 30.0, 42.0, 8.0, 4.0, part, RED, DIM);
            u
        };
        // rows of the inside: 6 of them, 40 px each
        let reds = |u: &Ui| u.quads.iter().filter(|q| q.colour == RED).map(|q| (q.rect[2] * q.rect[3]) as usize).sum::<usize>();
        assert_eq!((reds(&fill(0.0)), reds(&fill(0.5)), reds(&fill(1.0)), reds(&fill(7.0))), (0, 120, 240, 240));
        let u = fill(0.5);
        let ink: Vec<&UiQuad> = u.quads.iter().filter(|q| q.colour == INK).collect();
        assert_eq!(ink.iter().map(|q| (q.rect[2] * q.rect[3]) as usize).sum::<usize>(), 42 * 8);
        // the fill starts one px inside the edge on every row it is on
        for q in u.quads.iter().filter(|q| q.colour == RED) {
            let edge = ink.iter().find(|i| i.rect[1] <= q.rect[1] && i.rect[1] + i.rect[3] > q.rect[1]).unwrap();
            assert_eq!(q.rect[0], edge.rect[0] + 1.0);
        }
    }

    #[test]
    fn a_ui_at_the_windows_resolution_knows_where_the_picture_is() {
        // a 1920 x 1080 window, a 480 x 270 picture at 3 screen px to the px in the middle of it, 2 screen px to the UI px
        let mut u = Ui::default();
        u.clear_screen([1920.0, 1080.0], 2.0, [240.0, 135.0, 1440.0, 810.0], 3.0);
        assert_eq!((u.size, u.px, u.zoom), ([960.0, 540.0], 2.0, 1.5));
        u.view = View { center: [100.0, 100.0], angle: 0.0, squash: 0.5, rise: 1.0 };
        // the camera's middle is the middle of the picture; 10 px east and 20 px up is 10 and 20 picture px from there
        assert_eq!(u.over([100.0, 100.0], 0.0), [480.0, 270.0]);
        assert_eq!(u.over([110.0, 100.0], 20.0), [495.0, 240.0]);
        // text and rectangles land on whole screen px, which are half UI px here
        u.rect(10.26, 10.0, 5.0, 5.0, WHITE);
        assert_eq!(u.quads[0].rect, [10.5, 10.0, 5.0, 5.0]);
        // in the picture's own px nothing has changed
        let mut plain = Ui::default();
        plain.clear([480.0, 270.0]);
        plain.view = u.view;
        assert_eq!(plain.over([110.0, 100.0], 20.0), [250.0, 115.0]);
        let mut never = Ui::default();
        never.size = [480.0, 270.0];
        never.view = u.view;
        assert_eq!(never.over([110.0, 100.0], 20.0), [250.0, 115.0]);
    }

    #[test]
    fn a_finer_grid_gives_finer_shapes_and_the_same_rectangles() {
        let (mut coarse, mut fine) = (ui(1.0), ui(4.0));
        for u in [&mut coarse, &mut fine] {
            u.rect(10.2, 10.0, 20.0, 5.0, WHITE);
            u.disc(50.0, 50.0, 10.0, WHITE);
        }
        assert_eq!(coarse.quads[0].rect, [10.0, 10.0, 20.0, 5.0]);
        assert_eq!(fine.quads[0].rect, [10.25, 10.0, 20.0, 5.0]);
        // four times the rows, every one a quarter of a UI px tall
        assert!(fine.quads.len() > coarse.quads.len() * 3);
        assert!(fine.quads[1..].iter().all(|q| (q.rect[3] * 4.0).fract() == 0.0));
        // a shape never reaches past the UI's edge
        let mut u = ui(1.0);
        u.disc(0.0, 0.0, 5000.0, WHITE);
        assert_eq!(count(&painted(&u, 100, 100)), 10_000);
        assert_eq!(u.quads.len(), 1);
    }

    #[test]
    fn shapes_given_far_or_broken_numbers_stay_inside_the_ui_and_do_not_panic() {
        // a thin line to a place far outside is the same px inside as far as it goes, and nothing outside
        let mut u = ui(1.0);
        u.line([10.0, 10.0], [50_000.0, 30_000.0], 1.0, WHITE);
        let px = painted(&u, 100, 100);
        assert_eq!(count(&px), 90);
        assert!(u.quads.iter().all(|q| q.rect[0] >= 0.0 && q.rect[1] >= 0.0 && q.rect[0] + q.rect[2] <= 100.0 && q.rect[1] + q.rect[3] <= 100.0));
        assert_eq!((px[10 * 100 + 10], px[63 * 100 + 99]), (1, 1));
        for (a, b) in [([-500.0, 50.0], [700.0, 50.0]), ([50.0, 900.0], [50.0, -900.0]), ([-40.0, -40.0], [3e9, 3e9])] {
            let mut u = ui(1.0);
            u.line(a, b, 1.0, WHITE);
            assert_eq!(count(&painted(&u, 100, 100)), 100, "{a:?} to {b:?}");
        }
        // wholly outside: nothing
        let mut u = ui(1.0);
        u.line([-50.0, -5.0], [500.0, -5.0], 1.0, WHITE);
        u.line([120.0, 10.0], [120.0, 90.0], 1.0, WHITE);
        u.line([300.0, 300.0], [300.0, 300.0], 1.0, WHITE);
        assert!(u.quads.is_empty());
        // numbers that are none draw nothing, or something inside the UI, and never panic
        let mut u = ui(1.0);
        u.line([10.0, 10.0], [f32::NAN, 5.0], 1.0, WHITE);
        u.line([10.0, 10.0], [f32::INFINITY, 5.0], 3.0, WHITE);
        u.arc(f32::NAN, 5.0, 10.0, 2.0, 0.0, 1.0, WHITE);
        u.disc(50.0, 50.0, f32::INFINITY, WHITE);
        u.disc(50.0, f32::NAN, 10.0, WHITE);
        u.slant(10.0, 10.0, 20.0, 5.0, f32::NAN, WHITE);
        u.slant(10.0, 10.0, 20.0, 5.0, 1e30, WHITE);
        u.slant(10.0, 10.0, 20.0, 5.0, -1e30, WHITE);
        painted(&u, 100, 100);
    }

    #[test]
    fn parts_of_a_circle_side_by_side_share_no_px() {
        // the middle on a corner of four px, and on the middle of one, where px lie just on the ends of the parts
        for (c, r) in [(50.0f32, 20.0f32), (50.5, 20.5)] {
            let (mut parts, mut whole) = (ui(1.0), ui(1.0));
            for n in 0..8 {
                parts.pie(c, c, r, TURN * n as f32 / 8.0, TURN * (n + 1) as f32 / 8.0, WHITE);
            }
            whole.disc(c, c, r, WHITE);
            let (px, all) = (painted(&parts, 100, 100), painted(&whole, 100, 100));
            // every px of the disc once; only the one in the very middle is in every part
            let twice = (0..10_000).filter(|&i| px[i] > 1).count();
            assert_eq!(twice, if c.fract() == 0.0 { 0 } else { 1 }, "middle at {c}");
            assert!((0..10_000).all(|i| (px[i] > 0) == (all[i] > 0)), "middle at {c}");
        }
    }

    #[test]
    fn keys_choose_change_and_take() {
        let mut m = menu();
        let press = |f: fn(&mut UiInput)| {
            let mut i = UiInput::default();
            f(&mut i);
            i
        };
        assert_eq!(m.step(&press(|i| i.right = true), SIZE), Some(Did::Set(0)));
        assert!(matches!(m.items[0], Item::Slider(_, v) if (v - 0.55).abs() < 1e-6));
        assert_eq!(m.step(&press(|i| i.accept = true), SIZE), None);
        assert_eq!(m.step(&press(|i| i.down = true), SIZE), Some(Did::Moved));
        assert_eq!(m.step(&press(|i| i.accept = true), SIZE), Some(Did::Set(1)));
        assert!(matches!(m.items[1], Item::Switch(_, false)));
        m.step(&press(|i| i.down = true), SIZE);
        assert_eq!(m.step(&press(|i| i.accept = true), SIZE), Some(Did::Took(2)));
    }

    #[test]
    fn the_mouse_drags_a_slider_and_lets_go() {
        let mut m = menu();
        let rows = m.rows(SIZE);
        let (x, y) = (Menu::track(&rows[0]), rows[0][1] + 5.0);
        let at = |x: f32, y: f32, click: bool, held: bool| UiInput { pointer: Some([x, y]), moved: true, click, held, ..UiInput::default() };
        assert_eq!(m.step(&at(x, y, true, true), SIZE), Some(Did::Set(0)));
        // held, it follows the mouse even off its line and past its end
        assert_eq!(m.step(&at(x + 500.0, rows[2][1] + 5.0, false, true), SIZE), Some(Did::Set(0)));
        assert!(matches!(m.items[0], Item::Slider(_, v) if v == 1.0));
        assert_eq!(m.step(&at(x, rows[1][1] + 5.0, false, false), SIZE), Some(Did::Moved));
        assert!(matches!(m.items[0], Item::Slider(_, v) if v == 1.0));
    }
}
